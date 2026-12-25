//! The minute loop's part: each way that is set, planned from where the owner
//! is, and kept for the screen.

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Europe::London;
use sqlx::MySqlPool;

use super::following::on_platform;
use super::kept::{self, Kept, Measured, Station};
use super::trains::{StopOrders, boarded, catches};
use super::{
    Bound, Catch, Commute, HealthNow, Here, Phase, StationWalk, Trouble, Usual, due, notice, phase,
};
use crate::alerts::Ntfy;
use crate::health::Health;
use crate::history::{self, Entry, Outcome};
use crate::itinerary::Geo;
use crate::leave::FRESH_NEAR;
use crate::saved;
use crate::state::AppState;
use crate::status::transitous::metres;
use crate::tfl::{LineStatus, Route, Tfl};

/// The walk is asked of health at most this often: it moves with months of
/// days, not minutes.
const WALK_FRESH: Duration = Duration::hours(6);

/// One way of the commute: where it starts and ends.
#[derive(Debug, Clone, Copy)]
struct Way {
    bound: Bound,
    from: Geo,
    to: Geo,
}

/// The ways whose two ends are set.
async fn ways(pool: &MySqlPool, user: &str) -> Result<Vec<Way>> {
    let mut out = Vec::new();
    for bound in Bound::BOTH {
        let from = saved::get(pool, user, bound.from()).await?;
        let to = saved::get(pool, user, bound.to()).await?;
        if let (Some(from), Some(to)) = (from, to) {
            out.push(Way {
                bound,
                from: from.geo(),
                to: to.geo(),
            });
        }
    }
    Ok(out)
}

/// Plans each way the owner is on, or could soon start, and forgets one that
/// is over; the way planned, if any. One way failing (TfL not answering)
/// leaves its last plan standing and the other way planned.
pub async fn plan_due(app: &AppState, user: &str, now: DateTime<Utc>) -> Result<Option<Bound>> {
    let ways = ways(&app.pool, user).await?;
    if ways.is_empty() {
        return Ok(None);
    }
    let track = crate::position::track(&app.pool, user)
        .await?
        .filter(|t| t.sure().is_some_and(|p| now - p.taken <= FRESH_NEAR));
    let health = health_now(app).await;
    let mut planned = None;
    for way in ways {
        let kept = kept::load(&app.pool, user, way.bound).await?;
        let today = now.with_timezone(&London).date_naive();
        let station_at = kept.station_on(today).map(|(_, at)| at);
        let here = Here::seen(
            way.from,
            way.to,
            station_at,
            kept.there_since,
            track,
            health,
        );
        let planner = Planner {
            app,
            tfl: Tfl {
                http: &app.http,
                base: &app.cfg.tfl_base_url,
            },
            way,
            today,
            now,
        };
        let was_on = kept.plan.is_some();
        let next = match planner.step(&kept, &here).await {
            Ok(Some(next)) => next,
            Ok(None) if was_on => kept.over(),
            Ok(None) => continue,
            Err(e) => {
                tracing::warn!(bound = way.bound.as_str(), "commute not planned: {e:#}");
                let outcome = Outcome::Failed(format!("{e:#}"));
                planner.note(user, &here, kept.left_at, outcome).await;
                continue;
            }
        };
        let next = planner.warn(user, next).await;
        kept::save(&app.pool, user, way.bound, &next).await?;
        let outcome = next.plan.as_ref().map_or(Outcome::Over, Outcome::Planned);
        planner.note(user, &here, next.left_at, outcome).await;
        if next.plan.is_some() {
            planned = Some(way.bound);
        }
    }
    Ok(planned)
}

/// What health sees the owner doing; none when it cannot say.
async fn health_now(app: &AppState) -> Option<HealthNow> {
    let cfg = app.cfg.health.as_ref()?;
    let health = Health {
        http: &app.http,
        cfg,
    };
    match health.now().await {
        Ok(now) => HealthNow::read(&now?),
        Err(e) => {
            tracing::warn!("health's now not read: {e:#}");
            None
        }
    }
}

/// One way, this minute.
struct Planner<'a> {
    app: &'a AppState,
    tfl: Tfl<'a>,
    way: Way,
    /// London's date.
    today: NaiveDate,
    now: DateTime<Utc>,
}

impl Planner<'_> {
    /// Adds this minute to the history.
    async fn note(
        &self,
        user: &str,
        here: &Here,
        left_at: Option<DateTime<Utc>>,
        outcome: Outcome<'_>,
    ) {
        let entry = Entry::Commute {
            bound: self.way.bound,
            here,
            left_at,
            outcome,
        };
        history::add(&self.app.pool, user, self.now, &entry).await;
    }

    /// Tells the owner what they should hear about this minute's plan, if
    /// anything, and keeps what was noticed. A message that did not go is not
    /// told: the next minute tries again.
    async fn warn(&self, user: &str, next: Kept) -> Kept {
        let Some(plan) = &next.plan else {
            return next;
        };
        let (noticed, warning) = notice(next.warned.as_ref(), plan);
        let warned = match (warning, &self.app.cfg.ntfy) {
            (Some(w), Some(cfg)) => {
                let to = Ntfy {
                    http: &self.app.http,
                    base: &cfg.url,
                    token: &cfg.token,
                };
                match to.send(&w.alert).await {
                    Ok(()) => {
                        let entry = Entry::Alert {
                            about: self.way.bound.as_str(),
                            alert: &w.alert,
                        };
                        history::add(&self.app.pool, user, self.now, &entry).await;
                        w.then
                    }
                    Err(e) => {
                        tracing::warn!("commute warning not sent: {e:#}");
                        noticed
                    }
                }
            }
            _ => noticed,
        };
        Kept {
            warned: Some(warned),
            ..next
        }
    }

    /// What to keep next, or `None` when there is no commute this way.
    async fn step(&self, kept: &Kept, here: &Here) -> Result<Option<Kept>> {
        let before = kept.before();
        let in_hours = due(self.way.bound, self.now);
        let Some(phase) = phase(before.as_ref(), *here, in_hours, self.now) else {
            return Ok(None);
        };
        // Left when first not at the start.
        let left_at = (phase != Phase::Start).then(|| kept.left_at.unwrap_or(self.now));
        let next = match phase {
            Phase::Aboard => self.aboard(kept, here),
            Phase::Start | Phase::Way | Phase::Station => {
                Some(self.to_catch(phase, kept, here).await?)
            }
        };
        Ok(next.map(|k| Kept {
            left_at,
            there_since: here.at_station,
            ..k
        }))
    }

    /// Before boarding: the trains to catch from the day's station. Only the
    /// planner's routes are needed: without the live board the timetable
    /// stands, and without the lines' status the plan says it is not known.
    async fn to_catch(&self, phase: Phase, kept: &Kept, here: &Here) -> Result<Kept> {
        // The planner's walk stands in until health has measured the owner's.
        let (station, planners_walk) = match kept.station_on(self.today) {
            Some((s, _)) => (s.clone(), None),
            None => {
                let (s, walk_min) = self.find_station().await?;
                (s, Some(walk_min))
            }
        };
        let measured = self
            .walk(kept.walk.as_ref(), planners_walk)
            .await
            .context("no walk to the station known")?;
        let walk = &measured.walk;
        let whole_m = station.at.map(|s| metres(self.way.from, s));
        let on_platform = on_platform(phase, here, walk, whole_m, self.now);

        let routes = self
            .tfl
            .plan(&station.id, &latlon(self.way.to), on_platform)
            .await?;
        // The usual line too: when it is not offered, its trouble is why.
        let usual = measured.usual.as_ref();
        let usual_id = usual.and_then(Usual::line_id);
        let mut lines: Vec<String> = routes
            .iter()
            .flat_map(|r| r.disrupted.iter().chain([&r.first.line]))
            .chain(&usual_id)
            .cloned()
            .collect();
        lines.sort();
        lines.dedup();
        let (arrivals, troubles, orders) = tokio::join!(
            self.tfl.arrivals(&station.id),
            self.tfl.troubles(&lines),
            self.stop_orders(&routes),
        );
        let arrivals = or_unknown(arrivals).unwrap_or_default();
        let catches = catches(&routes, &arrivals, &orders, on_platform, walk);
        let troubles = or_unknown(troubles).map(|all| {
            all.into_iter()
                .map(|s| trouble(s, &routes, usual_id.as_deref()))
                .collect()
        });
        let plan = Commute {
            bound: self.way.bound,
            phase,
            station: station.name.clone(),
            walk: walk.clone(),
            longer_min: usual.and_then(|u| longer(u, catches.first()?)),
            catches,
            troubles,
            planned_at: self.now,
        };
        Ok(Kept {
            station: Some(station),
            walk: Some(measured),
            plan: Some(plan),
            ..kept.clone()
        })
    }

    /// Aboard: the train is told once, and the screen goes on saying when it
    /// arrives. `None` without a plan to go on from.
    fn aboard(&self, kept: &Kept, here: &Here) -> Option<Kept> {
        let mut plan = kept.plan.clone()?;
        if plan.phase != Phase::Aboard {
            let began = here.boarded_at(self.now).unwrap_or(self.now);
            plan.catches = boarded(&plan.catches, began).into_iter().collect();
            plan.phase = Phase::Aboard;
        }
        plan.planned_at = self.now;
        Some(Kept {
            plan: Some(plan),
            ..kept.clone()
        })
    }

    /// The day's station, where TfL's first way from the start boards, and
    /// the minutes TfL gives the walk there.
    async fn find_station(&self) -> Result<(Station, i64)> {
        let ways = self
            .tfl
            .plan(&latlon(self.way.from), &latlon(self.way.to), self.now)
            .await?;
        let first = ways.into_iter().next().context("TfL knows no way")?;
        let station = Station {
            id: first.first.stop,
            name: first.first.stop_name,
            at: first.first.at,
            day: self.today,
        };
        Ok((station, first.walk_before))
    }

    /// The walk: as kept for [`WALK_FRESH`], then asked of health again; the
    /// old one when health cannot say, and the planner's when there is none.
    async fn walk(&self, kept: Option<&Measured>, planners_min: Option<i64>) -> Option<Measured> {
        if let Some(m) = kept.filter(|m| self.now - m.at < WALK_FRESH) {
            return Some(m.clone());
        }
        let by_health = self.journeys().await.and_then(|j| {
            Some(Measured {
                walk: StationWalk::by_health(&j)?,
                usual: Usual::by_health(&j),
                at: self.now,
            })
        });
        by_health.or_else(|| kept.cloned()).or_else(|| {
            Some(Measured {
                walk: StationWalk::by_planner(planners_min?),
                usual: None,
                at: self.now,
            })
        })
    }

    /// The owner's journeys this way, as health has measured them.
    async fn journeys(&self) -> Option<health_api::v1::Journeys> {
        let cfg = self.app.cfg.health.as_ref()?;
        let health = Health {
            http: &self.app.http,
            cfg,
        };
        match health.journeys(self.way.from, self.way.to).await {
            Ok(j) => Some(j),
            Err(e) => {
                tracing::warn!("health's journeys not read: {e:#}");
                None
            }
        }
    }

    /// The stop order of each first ride's line and direction, kept for the
    /// day. One TfL could not give is left out: its trains are not told apart.
    async fn stop_orders(&self, routes: &[Route]) -> StopOrders {
        let mut out = StopOrders::new();
        for r in routes {
            let key = (r.first.line.clone(), r.first.direction.clone());
            if out.contains_key(&key) {
                continue;
            }
            if let Some(order) = self.app.stop_order(&key, self.today) {
                out.insert(key, order);
                continue;
            }
            match self.tfl.stop_order(&key.0, &key.1).await {
                Ok(order) => {
                    self.app
                        .keep_stop_order(key.clone(), self.today, order.clone());
                    out.insert(key, order);
                }
                Err(e) => tracing::warn!("TfL's stop order not read: {e:#}"),
            }
        }
        out
    }
}

/// A line's status as the owner meets it: on their stretch when a way offered
/// rides it there, or when it is their usual line and no way offered takes it.
fn trouble(s: LineStatus, routes: &[Route], usual: Option<&str>) -> Trouble {
    let id = s.id.as_str();
    let ridden = routes.iter().any(|r| r.disrupted.iter().any(|d| d == id));
    let left_out = usual == Some(id) && !routes.iter().any(|r| r.first.line == id);
    Trouble {
        serious: s.serious(),
        yours: ridden || left_out,
        line: s.line,
        status: s.status,
        reason: s.reason,
    }
}

/// A way this much longer than usual is worth saying so.
const LONGER_MIN: i64 = 10;

/// How much longer than usual `c` takes, door to door, when worth saying.
fn longer(usual: &Usual, c: &Catch) -> Option<i64> {
    let today = (c.arrives - c.leave_by).num_minutes();
    Some(today - usual.door_min.round() as i64).filter(|m| *m >= LONGER_MIN)
}

/// `None`, logged, for an answer the plan can go without.
fn or_unknown<T>(answer: Result<T>) -> Option<T> {
    answer
        .inspect_err(|e| tracing::warn!("commute planned without: {e:#}"))
        .ok()
}

fn latlon(g: Geo) -> String {
    format!("{:.6},{:.6}", g.lat, g.lon)
}
