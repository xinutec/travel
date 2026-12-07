//! The commute, both ways, by what London runs now: to work on a weekday
//! morning while the owner is at home, and home on a weekday afternoon and
//! evening while they are at work. The minute loop plans it: the owner's own
//! walk to the station (health's journeys for that way, else the planner's),
//! TfL's fastest routes from the platform, and the live train each would
//! catch. The card shows what the loop last kept; the server decides, as for
//! leave times.

use anyhow::Result;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc, Weekday};
use chrono_tz::Europe::London;
use serde::{Deserialize, Serialize};
use sqlx::MySqlPool;
use ts_rs::TS;

use crate::itinerary::Geo;
use crate::saved::{self, Role};
use crate::state::AppState;
use crate::status::transitous::metres;
use crate::tfl::{Arrival, LineStatus, Route, Tfl};

/// Where the commute is bound, and so where it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Bound {
    /// From home, in the morning.
    Work,
    /// From work, in the afternoon and evening.
    Home,
}

impl Bound {
    pub const BOTH: [Bound; 2] = [Bound::Work, Bound::Home];

    fn as_str(self) -> &'static str {
        match self {
            Bound::Work => "work",
            Bound::Home => "home",
        }
    }

    fn from(self) -> Role {
        match self {
            Bound::Work => Role::Home,
            Bound::Home => Role::Work,
        }
    }

    fn to(self) -> Role {
        match self {
            Bound::Work => Role::Work,
            Bound::Home => Role::Home,
        }
    }

    /// London hours, from and until. To work: from the first trains until
    /// the owner's latest measured leaving (13:36), with a margin. Home: from
    /// then until midnight (their latest measured, 21:56).
    fn hours(self) -> (u32, u32) {
        match self {
            Bound::Work => (5, 14),
            Bound::Home => (14, 24),
        }
    }
}

/// At home or at work is a fresh position within this of the place.
const AT_PLACE_M: f64 = 150.0;

/// The walk is asked of health at most this often: it moves with months of
/// days, not minutes.
const WALK_FRESH: Duration = Duration::hours(6);

/// The card shows a plan no older than this; an older one means the loop
/// stopped planning (the owner left).
pub const SHOWN_FOR: Duration = Duration::minutes(5);

/// Time to get out of the door before the walk: the lift, a coat. Health's
/// walk starts when the owner leaves the building, so this is not in it, and
/// a leave-by a minute away is no use.
const READY: Duration = Duration::minutes(5);

/// How many trains the card offers.
const CATCHES: usize = 3;

/// Where the walk's minutes come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum WalkSource {
    /// The owner's own walks, as health measured them.
    Health,
    /// TfL's planner, until health knows.
    Planner,
}

/// The walk from where the owner is to the platform, in minutes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StationWalk {
    /// Most days.
    pub median_min: f64,
    /// Four days in five: what leaving is timed by.
    pub p80_min: f64,
    /// Walks measured; 0 from the planner.
    pub n: u32,
    pub source: WalkSource,
}

/// One train to catch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Catch {
    /// "Metropolitan".
    pub line: String,
    /// Where the train is going, when the live board says.
    pub towards: Option<String>,
    /// Leave by: the departure less the walk most days take at most.
    #[ts(type = "string")]
    pub leave_by: DateTime<Utc>,
    #[ts(type = "string")]
    pub departs: DateTime<Utc>,
    /// At the other end: the planner's ride, moved by how the live train
    /// differs.
    #[ts(type = "string")]
    pub arrives: DateTime<Utc>,
    pub changes: u32,
    /// Whether `departs` is a live prediction, not the timetable.
    pub live: bool,
}

/// The commute as the card shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Commute {
    pub bound: Bound,
    pub station: String,
    pub walk: StationWalk,
    /// Soonest there first.
    pub catches: Vec<Catch>,
    /// Lines on these routes not on Good Service.
    pub troubles: Vec<LineStatus>,
    #[ts(type = "string")]
    pub planned_at: DateTime<Utc>,
}

/// Whether `now` is in `bound`'s hours: Monday to Friday, London time.
pub fn due(bound: Bound, now: DateTime<Utc>) -> bool {
    let local = now.with_timezone(&London);
    let (from, until) = bound.hours();
    !matches!(local.weekday(), Weekday::Sat | Weekday::Sun) && (from..until).contains(&local.hour())
}

/// The trains worth catching from the platform at `on_platform`: for each
/// route, the live train on its line and direction nearest its timetabled one
/// (the timetable's when the board has none), moved to the office by the same
/// difference. Soonest there first; fewer changes win a tie.
pub fn catches(
    routes: &[Route],
    arrivals: &[Arrival],
    on_platform: DateTime<Utc>,
    walk: &StationWalk,
) -> Vec<Catch> {
    let walk = Duration::seconds((walk.p80_min * 60.0).round() as i64);
    let mut out: Vec<Catch> = routes
        .iter()
        .filter_map(|r| {
            // The live train this route's timetabled one is: on its line and
            // direction, catchable, and nearest the time the planner gave.
            let board = arrivals
                .iter()
                .filter(|a| {
                    a.line == r.first.line
                        && a.direction == r.first.direction
                        && a.expected >= on_platform
                })
                .min_by_key(|a| (a.expected - r.first.departs).num_seconds().abs());
            let (departs, towards, live) = match board {
                Some(a) => (
                    a.expected,
                    Some(a.towards.clone()).filter(|t| !t.is_empty()),
                    true,
                ),
                None if r.first.departs >= on_platform => (r.first.departs, None, false),
                None => return None,
            };
            Some(Catch {
                line: r.first.line_name.clone(),
                towards,
                leave_by: departs - walk,
                departs,
                arrives: r.arrives + (departs - r.first.departs),
                changes: u32::try_from(r.changes).unwrap_or(u32::MAX),
                live,
            })
        })
        .collect();
    out.sort_by_key(|c| (c.arrives, c.changes));
    out.dedup_by(|a, b| a.line == b.line && a.departs == b.departs);
    out.truncate(CATCHES);
    out
}

/// The walk from health's journeys, when health has measured it.
pub fn walk_of(j: &health_api::v1::Journeys) -> Option<StationWalk> {
    let w = j.walking.as_ref()?;
    Some(StationWalk {
        median_min: w.median_min,
        p80_min: w.p80_min,
        n: w.n,
        source: WalkSource::Health,
    })
}

/// What the loop keeps between minutes, each way: the day's station and the
/// walk.
struct Kept {
    station: Option<(String, String, NaiveDate)>,
    walk: Option<(StationWalk, DateTime<Utc>)>,
}

async fn kept(pool: &MySqlPool, user: &str, bound: Bound) -> Result<Kept> {
    type KeptRow = (
        Option<String>,
        Option<String>,
        Option<NaiveDate>,
        Option<String>,
        Option<chrono::NaiveDateTime>,
    );
    let row: Option<KeptRow> = sqlx::query_as(
        "SELECT station, station_name, station_day, walk, walk_at FROM commute \
         WHERE user_id = ? AND bound = ?",
    )
    .bind(user)
    .bind(bound.as_str())
    .fetch_optional(pool)
    .await?;
    let Some((station, name, day, walk, walk_at)) = row else {
        return Ok(Kept {
            station: None,
            walk: None,
        });
    };
    Ok(Kept {
        station: station.zip(name).zip(day).map(|((s, n), d)| (s, n, d)),
        walk: walk
            .and_then(|w| serde_json::from_str(&w).ok())
            .zip(walk_at.map(|t| t.and_utc())),
    })
}

/// Forgets `bound`'s plan; the day's station and the walk stay.
pub async fn clear(pool: &MySqlPool, user: &str, bound: Bound) -> Result<()> {
    sqlx::query(
        "UPDATE commute SET plan = NULL, planned_at = NULL WHERE user_id = ? AND bound = ?",
    )
    .bind(user)
    .bind(bound.as_str())
    .execute(pool)
    .await?;
    Ok(())
}

/// The plan the card shows, if one was made in the last [`SHOWN_FOR`]; the
/// newer, should both ways have one.
pub async fn shown(pool: &MySqlPool, user: &str, now: DateTime<Utc>) -> Result<Option<Commute>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT plan FROM commute WHERE user_id = ? AND planned_at >= ? \
         ORDER BY planned_at DESC LIMIT 1",
    )
    .bind(user)
    .bind((now - SHOWN_FOR).naive_utc())
    .fetch_optional(pool)
    .await?;
    Ok(row
        .and_then(|(p,)| p)
        .and_then(|p| serde_json::from_str(&p).ok()))
}

fn latlon(g: Geo) -> String {
    format!("{:.6},{:.6}", g.lat, g.lon)
}

/// Plans each way that is due and starts where the owner is; forgets the
/// plan of each that is not. Returns the way planned, if one was.
pub async fn plan_due_with(
    app: &AppState,
    user: &str,
    now: DateTime<Utc>,
) -> Result<Option<Bound>> {
    let mut planned = None;
    for bound in Bound::BOTH {
        if plan_one(app, user, bound, now).await? {
            planned = Some(bound);
        }
    }
    Ok(planned)
}

async fn plan_one(app: &AppState, user: &str, bound: Bound, now: DateTime<Utc>) -> Result<bool> {
    let from = saved::get(&app.pool, user, bound.from()).await?;
    let to = saved::get(&app.pool, user, bound.to()).await?;
    let pos = crate::leave::position(&app.pool, user).await?;
    let (Some(from), Some(to)) = (from, to) else {
        return Ok(false);
    };
    let there = pos.is_some_and(|p| {
        now - p.taken <= crate::leave::FRESH_NEAR && metres(p.at, from.geo()) <= AT_PLACE_M
    });
    if !due(bound, now) || !there {
        clear(&app.pool, user, bound).await?;
        return Ok(false);
    }
    let tfl = Tfl {
        http: &app.http,
        base: &app.cfg.tfl_base_url,
    };
    let kept = kept(&app.pool, user, bound).await?;
    let today = now.with_timezone(&London).date_naive();

    // The day's station, from the planner's way from where the owner is; its
    // walk stands in until health has measured the owner's own.
    let mut planner_walk = None;
    let (station, station_name) = match kept.station {
        Some((s, n, day)) if day == today => (s, n),
        _ => {
            let ways = tfl
                .plan(&latlon(from.geo()), &latlon(to.geo()), now)
                .await?;
            let Some(first) = ways.first() else {
                return Ok(false);
            };
            planner_walk = Some(first.walk_before);
            (first.first.stop.clone(), first.first.stop_name.clone())
        }
    };

    // The walk, and when it was taken: kept for `WALK_FRESH`, then asked of
    // health again; the planner's stands in until health has measured.
    let (walk, walk_at) = match kept.walk {
        Some((w, at)) if now - at < WALK_FRESH => (w, at),
        _ => {
            let measured = match &app.cfg.health {
                Some(cfg) => {
                    let health = crate::health::Health {
                        http: &app.http,
                        cfg,
                    };
                    match health.journeys(from.geo(), to.geo()).await {
                        Ok(j) => walk_of(&j),
                        Err(e) => {
                            tracing::warn!("health's journeys not read: {e:#}");
                            None
                        }
                    }
                }
                None => None,
            };
            match (measured, kept.walk, planner_walk) {
                (Some(w), _, _) => (w, now),
                (None, Some(old), _) => old,
                (None, None, Some(m)) => (
                    StationWalk {
                        median_min: m as f64,
                        p80_min: m as f64,
                        n: 0,
                        source: WalkSource::Planner,
                    },
                    now,
                ),
                (None, None, None) => return Ok(false),
            }
        }
    };

    // No leave-by sooner than `READY` from now.
    let on_platform = now + READY + Duration::seconds((walk.p80_min * 60.0).round() as i64);
    let routes = tfl.plan(&station, &latlon(to.geo()), on_platform).await?;
    let arrivals = tfl.arrivals(&station).await?;
    let mut lines: Vec<String> = routes.iter().map(|r| r.first.line.clone()).collect();
    lines.sort();
    lines.dedup();
    let troubles = tfl.troubles(&lines).await?;
    let commute = Commute {
        bound,
        station: station_name.clone(),
        walk: walk.clone(),
        catches: catches(&routes, &arrivals, on_platform, &walk),
        troubles,
        planned_at: now,
    };
    sqlx::query(
        "REPLACE INTO commute (user_id, bound, station, station_name, station_day, walk, walk_at, \
         plan, planned_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user)
    .bind(bound.as_str())
    .bind(&station)
    .bind(&station_name)
    .bind(today)
    .bind(serde_json::to_string(&walk)?)
    .bind(walk_at.naive_utc())
    .bind(serde_json::to_string(&commute)?)
    .bind(now.naive_utc())
    .execute(&app.pool)
    .await?;
    Ok(true)
}
