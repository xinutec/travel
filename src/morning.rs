//! A working morning: from home to work by what London runs now. On a weekday
//! morning, while the owner is at home, the minute loop plans it: the owner's
//! own walk to the station (health's journeys, else the planner's), TfL's
//! fastest routes from the platform, and the live train each would catch. The
//! card shows what the loop last kept; the server decides, as for leave times.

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

/// The hours of a morning, London time: from the first trains until the
/// owner's latest measured leaving (13:36 in their history), with a margin.
const FROM_HOUR: u32 = 5;
const UNTIL_HOUR: u32 = 14;

/// Home is where a fresh position within this is.
const AT_HOME_M: f64 = 150.0;

/// The walk is asked of health at most this often: it moves with months of
/// days, not minutes.
const WALK_FRESH: Duration = Duration::hours(6);

/// The card shows a plan no older than this; an older one means the loop
/// stopped planning (the owner left).
pub const SHOWN_FOR: Duration = Duration::minutes(5);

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

/// The walk from home to the platform, in minutes.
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
    /// Leave home by: the departure less the walk most days take at most.
    #[ts(type = "string")]
    pub leave_by: DateTime<Utc>,
    #[ts(type = "string")]
    pub departs: DateTime<Utc>,
    /// At work: the planner's ride, moved by how the live train differs.
    #[ts(type = "string")]
    pub arrives: DateTime<Utc>,
    pub changes: u32,
    /// Whether `departs` is a live prediction, not the timetable.
    pub live: bool,
}

/// The morning as the card shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Morning {
    pub station: String,
    pub walk: StationWalk,
    /// Soonest at work first.
    pub catches: Vec<Catch>,
    /// Lines on these routes not on Good Service.
    pub troubles: Vec<LineStatus>,
    #[ts(type = "string")]
    pub planned_at: DateTime<Utc>,
}

/// Whether `now` is in a working morning: Monday to Friday, London hours.
pub fn working_morning(now: DateTime<Utc>) -> bool {
    let local = now.with_timezone(&London);
    !matches!(local.weekday(), Weekday::Sat | Weekday::Sun)
        && (FROM_HOUR..UNTIL_HOUR).contains(&local.hour())
}

/// The trains worth catching from the platform at `on_platform`: for each
/// route, the live train on its line and direction nearest its timetabled one
/// (the timetable's when the board has none), moved to the office by the same
/// difference. Soonest at work first; fewer changes win a tie.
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

/// What the loop keeps between minutes: the day's station and the walk.
struct Kept {
    station: Option<(String, String, NaiveDate)>,
    walk: Option<(StationWalk, DateTime<Utc>)>,
}

async fn kept(pool: &MySqlPool, user: &str) -> Result<Kept> {
    type KeptRow = (
        Option<String>,
        Option<String>,
        Option<NaiveDate>,
        Option<String>,
        Option<chrono::NaiveDateTime>,
    );
    let row: Option<KeptRow> = sqlx::query_as(
        "SELECT station, station_name, station_day, walk, walk_at FROM morning WHERE user_id = ?",
    )
    .bind(user)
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

/// Forgets the plan; the day's station and the walk stay.
pub async fn clear(pool: &MySqlPool, user: &str) -> Result<()> {
    sqlx::query("UPDATE morning SET plan = NULL, planned_at = NULL WHERE user_id = ?")
        .bind(user)
        .execute(pool)
        .await?;
    Ok(())
}

/// The plan the card shows, if one was made in the last [`SHOWN_FOR`].
pub async fn shown(pool: &MySqlPool, user: &str, now: DateTime<Utc>) -> Result<Option<Morning>> {
    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT plan FROM morning WHERE user_id = ? AND planned_at >= ?")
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

/// Plans the morning when it is one and the owner is at home; otherwise
/// forgets the plan. Returns whether a plan was made.
pub async fn plan_due_with(app: &AppState, user: &str, now: DateTime<Utc>) -> Result<bool> {
    let home = saved::get(&app.pool, user, Role::Home).await?;
    let work = saved::get(&app.pool, user, Role::Work).await?;
    let pos = crate::leave::position(&app.pool, user).await?;
    let (Some(home), Some(work)) = (home, work) else {
        return Ok(false);
    };
    let at_home = pos.is_some_and(|p| {
        now - p.taken <= crate::leave::FRESH_NEAR && metres(p.at, home.geo()) <= AT_HOME_M
    });
    if !working_morning(now) || !at_home {
        clear(&app.pool, user).await?;
        return Ok(false);
    }
    let tfl = Tfl {
        http: &app.http,
        base: &app.cfg.tfl_base_url,
    };
    let kept = kept(&app.pool, user).await?;
    let today = now.with_timezone(&London).date_naive();

    // The day's station, from the planner's way from home; its walk stands
    // in until health has measured the owner's own.
    let mut planner_walk = None;
    let (station, station_name) = match kept.station {
        Some((s, n, day)) if day == today => (s, n),
        _ => {
            let ways = tfl
                .plan(&latlon(home.geo()), &latlon(work.geo()), now)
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
                    match health.journeys(home.geo(), work.geo()).await {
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

    let on_platform = now + Duration::seconds((walk.p80_min * 60.0).round() as i64);
    let routes = tfl.plan(&station, &latlon(work.geo()), on_platform).await?;
    let arrivals = tfl.arrivals(&station).await?;
    let mut lines: Vec<String> = routes.iter().map(|r| r.first.line.clone()).collect();
    lines.sort();
    lines.dedup();
    let troubles = tfl.troubles(&lines).await?;
    let morning = Morning {
        station: station_name.clone(),
        walk: walk.clone(),
        catches: catches(&routes, &arrivals, on_platform, &walk),
        troubles,
        planned_at: now,
    };
    sqlx::query(
        "REPLACE INTO morning (user_id, station, station_name, station_day, walk, walk_at, plan, planned_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user)
    .bind(&station)
    .bind(&station_name)
    .bind(today)
    .bind(serde_json::to_string(&walk)?)
    .bind(walk_at.naive_utc())
    .bind(serde_json::to_string(&morning)?)
    .bind(now.naive_utc())
    .execute(&app.pool)
    .await?;
    Ok(true)
}
