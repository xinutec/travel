//! The minute loop's part: each way that is set, planned from where the owner
//! is, and kept for the card.

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Europe::London;
use sqlx::MySqlPool;

use super::following::on_platform;
use super::kept::{self, Kept, Measured, Station};
use super::trains::{StopOrders, boarded, catches, ridden, ride_began};
use super::{Bound, Catch, Commute, HealthNow, Here, Phase, StationWalk, due, phase};
use crate::health::Health;
use crate::history::{self, Entry, Outcome};
use crate::itinerary::Geo;
use crate::saved;
use crate::state::AppState;
use crate::status::transitous::metres;
use crate::tfl::{Route, Tfl};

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
    let pos = crate::leave::position(&app.pool, user)
        .await?
        .filter(|p| now - p.taken <= crate::leave::FRESH_NEAR);
    let health = health_now(app).await;
    let mut planned = None;
    for way in ways {
        let kept = kept::load(&app.pool, user, way.bound).await?;
        let today = now.with_timezone(&London).date_naive();
        let station_at = kept.station_on(today).map(|(_, at)| at);
        let here = Here::seen(way.from, way.to, station_at, pos, health);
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
            Phase::Aboard => self.aboard(kept, here).await,
            Phase::Start | Phase::Way | Phase::Station => {
                Some(self.to_catch(phase, kept, here).await?)
            }
        };
        Ok(next.map(|k| Kept { left_at, ..k }))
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
        let mut lines: Vec<String> = routes.iter().map(|r| r.first.line.clone()).collect();
        lines.sort();
        lines.dedup();
        let (arrivals, troubles, orders) = tokio::join!(
            self.tfl.arrivals(&station.id),
            self.tfl.troubles(&lines),
            self.stop_orders(&routes),
        );
        let arrivals = or_unknown(arrivals).unwrap_or_default();
        let plan = Commute {
            bound: self.way.bound,
            phase,
            station: station.name.clone(),
            walk: walk.clone(),
            catches: catches(&routes, &arrivals, &orders, on_platform, walk),
            troubles: or_unknown(troubles),
            planned_at: self.now,
        };
        Ok(Kept {
            station: Some(station),
            walk: Some(measured),
            plan: Some(plan),
            left_at: kept.left_at,
        })
    }

    /// Aboard: the train is chosen once, and the card goes on saying when it
    /// arrives. `None` without a plan to go on from.
    async fn aboard(&self, kept: &Kept, here: &Here) -> Option<Kept> {
        let last = kept.plan.as_ref()?;
        let catches = if last.phase == Phase::Aboard {
            last.catches.clone()
        } else {
            let train = self.train_boarded(kept, here, &last.catches).await;
            train.into_iter().collect()
        };
        Some(Kept {
            plan: Some(Commute {
                phase: Phase::Aboard,
                catches,
                planned_at: self.now,
                ..last.clone()
            }),
            ..kept.clone()
        })
    }

    /// The train just boarded: the one from the day's station nearest when
    /// the ride began, as TfL times it (the plan's trains may all be later:
    /// it was made from a fix already aboard, or the owner ran for one it had
    /// given up). Else the last of the plan's to have left by now.
    async fn train_boarded(&self, kept: &Kept, here: &Here, planned: &[Catch]) -> Option<Catch> {
        let before = kept.before();
        let began = ride_began(here.health.as_ref(), before.as_ref(), planned, self.now);
        if let (Some(began), Some(station)) = (began, &kept.station) {
            let around = began - Duration::minutes(3);
            let to = latlon(self.way.to);
            match self.tfl.plan(&station.id, &to, around).await {
                Ok(routes) => {
                    if let Some(train) = ridden(&routes, began) {
                        return Some(train);
                    }
                }
                Err(e) => tracing::warn!("the train boarded not looked up: {e:#}"),
            }
        }
        boarded(planned, began.unwrap_or(self.now))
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
        let measured_now = |walk| Measured { walk, at: self.now };
        if let Some(walk) = self.walk_by_health().await {
            return Some(measured_now(walk));
        }
        kept.cloned()
            .or_else(|| planners_min.map(|m| measured_now(StationWalk::by_planner(m))))
    }

    async fn walk_by_health(&self) -> Option<StationWalk> {
        let cfg = self.app.cfg.health.as_ref()?;
        let health = Health {
            http: &self.app.http,
            cfg,
        };
        match health.journeys(self.way.from, self.way.to).await {
            Ok(j) => StationWalk::by_health(&j),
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

/// `None`, logged, for an answer the plan can go without.
fn or_unknown<T>(answer: Result<T>) -> Option<T> {
    answer
        .inspect_err(|e| tracing::warn!("commute planned without: {e:#}"))
        .ok()
}

fn latlon(g: Geo) -> String {
    format!("{:.6},{:.6}", g.lat, g.lon)
}
