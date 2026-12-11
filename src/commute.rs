//! The commute, both ways, by what London runs now: to work on a weekday
//! morning while the owner is at home, and home on a weekday afternoon and
//! evening while they are at work. The minute loop plans it: the owner's own
//! walk to the station (health's journeys for that way, else the planner's),
//! TfL's fastest routes from the platform, and the live train each would
//! catch. The card shows what the loop last kept; the server decides, as for
//! leave times.

use std::collections::HashMap;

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
use crate::tfl::{Arrival, LineStatus, Route, StopOrder, Tfl};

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

/// At the station: a fresh position within this of it. A big interchange
/// (King's Cross) spreads its entrances that far.
const AT_STATION_M: f64 = 250.0;

/// From the station's door to the platform.
const TO_PLATFORM: Duration = Duration::minutes(2);

/// A commute under way goes on only while the loop kept planning it: a gap
/// longer than this (the server down, the phone silent above ground) ends it.
const GOES_ON: Duration = Duration::minutes(15);

/// No commute takes longer than this from leaving.
const LONGEST: Duration = Duration::hours(2);

/// Aboard, the card stays until this after the train's arrival, unless the
/// owner is seen at the other end first.
const AFTER_ARRIVAL: Duration = Duration::minutes(15);

/// Health's account of now counts while it is no further behind than this.
const HEALTH_FRESH: Duration = Duration::minutes(5);

/// Past the station: a fix this much farther from the start than the
/// station is, after a train has left, is on it (no walk goes that way
/// first).
const BEYOND_M: f64 = 500.0;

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

/// How far along the commute the owner is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Phase {
    /// Still where it starts: when to leave.
    Start,
    /// Left, walking to the station: which train they will be in time for.
    Way,
    /// At the station: the next trains, live when the board reaches them.
    Station,
    /// On a train: when it gets there.
    Aboard,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Phase::Start => "start",
            Phase::Way => "way",
            Phase::Station => "station",
            Phase::Aboard => "aboard",
        }
    }

    fn parse(s: &str) -> Option<Phase> {
        Some(match s {
            "start" => Phase::Start,
            "way" => Phase::Way,
            "station" => Phase::Station,
            "aboard" => Phase::Aboard,
            _ => return None,
        })
    }
}

/// The commute as the card shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Commute {
    pub bound: Bound,
    pub phase: Phase,
    pub station: String,
    pub walk: StationWalk,
    /// Soonest there first.
    pub catches: Vec<Catch>,
    /// Lines on these routes not on Good Service.
    pub troubles: Vec<LineStatus>,
    #[ts(type = "string")]
    pub planned_at: DateTime<Utc>,
}

/// Whether `a` goes as far as `r`'s first ride is taken: not when its line's
/// stop order says it ends before; yes when that cannot be told.
fn goes_far_enough(orders: &StopOrders, r: &Route, a: &Arrival) -> bool {
    let (Some(end), Some(order)) = (
        &a.destination,
        orders.get(&(a.line.clone(), a.direction.clone())),
    ) else {
        return true;
    };
    order.reaches(&r.first.stop, &r.first.alights, end) != Some(false)
}

/// Whether `now` is in `bound`'s hours: Monday to Friday, London time.
pub fn due(bound: Bound, now: DateTime<Utc>) -> bool {
    let local = now.with_timezone(&London);
    let (from, until) = bound.hours();
    !matches!(local.weekday(), Weekday::Sat | Weekday::Sun) && (from..until).contains(&local.hour())
}

/// Each line's stop order, by line id and direction.
pub type StopOrders = HashMap<(String, String), StopOrder>;

/// The trains worth catching from the platform at `on_platform`: for each
/// route, the live train on its line and direction nearest its timetabled one
/// (the timetable's when the board has none), moved to the office by the same
/// difference. A train the board says ends short of where the ride is left is
/// not that route's; one whose end is unknown may be. Soonest there first;
/// fewer changes win a tie.
pub fn catches(
    routes: &[Route],
    arrivals: &[Arrival],
    orders: &StopOrders,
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
                        && goes_far_enough(orders, r, a)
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

/// Where the owner is, as the last fresh position says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Here {
    /// A position within the last half hour.
    pub fresh: bool,
    pub at_start: bool,
    pub at_end: bool,
    /// Metres to the day's station, when both are known and the position is
    /// fresh.
    pub to_station_m: Option<f64>,
    /// When the position was taken.
    pub seen_at: Option<DateTime<Utc>>,
    /// A fresh fix well past the station, seen from the start.
    pub beyond_station: bool,
    /// What health's decoded day says the owner is doing.
    pub health: Option<HealthNow>,
}

/// Health's account of now (`/internal/v1/now`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HealthNow {
    pub doing: health_api::v1::Doing,
    pub since: DateTime<Utc>,
    /// Observed up to.
    pub until: DateTime<Utc>,
}

/// The last plan, as the loop kept it.
#[derive(Debug, Clone, PartialEq)]
pub struct Before {
    pub phase: Phase,
    pub planned_at: DateTime<Utc>,
    pub left_at: Option<DateTime<Utc>>,
    /// The train the plan put first.
    pub first: Option<Catch>,
}

/// How far along the commute the owner is now, or `None` when there is no
/// commute to show: not its hours at the start, arrived, or not under way.
/// Leaving the start begins it; it goes on while the loop keeps planning it.
pub fn phase(before: Option<&Before>, here: Here, due: bool, now: DateTime<Utc>) -> Option<Phase> {
    use health_api::v1::Doing;
    if here.at_end {
        return None;
    }
    // Health's account, when it is recent: it sees leaving and boarding from
    // the shape of the fixes, before a radius does and underground.
    let told = here.health.filter(|h| now - h.until <= HEALTH_FRESH);
    let on_train = told.is_some_and(|h| h.doing == Doing::Train);
    let moving =
        told.is_some_and(|h| matches!(h.doing, Doing::Walking | Doing::Train | Doing::Driving));
    if here.at_start && !moving {
        return due.then_some(Phase::Start);
    }
    // Moving within the start's radius begins the commute only from a plan
    // there: health may call any walk a walk.
    if here.at_start && before.is_none() {
        return None;
    }
    // Under way only after a plan, recently, and not for ever.
    let b = before.filter(|b| now - b.planned_at <= GOES_ON)?;
    if b.left_at.is_some_and(|left| now - left > LONGEST) {
        return None;
    }
    let near = here.to_station_m.is_some_and(|m| m <= AT_STATION_M);
    let gone = b.first.as_ref().is_some_and(|c| now >= c.departs);
    // Seen at the station after the train left. Underground the phone has no
    // fix, so the last one, at the entrance, stays fresh for a while: it says
    // nothing about after the departure.
    let still_there = near
        && b.first
            .as_ref()
            .is_some_and(|c| here.seen_at.is_some_and(|t| t >= c.departs));
    match b.phase {
        Phase::Aboard => {
            let landed = b
                .first
                .as_ref()
                .is_none_or(|c| now > c.arrives + AFTER_ARRIVAL);
            (!landed).then_some(Phase::Aboard)
        }
        // Health says a train: on it.
        _ if on_train => Some(Phase::Aboard),
        // The train has gone and the owner was not seen at the station since:
        // on it.
        Phase::Station if gone && !still_there => Some(Phase::Aboard),
        // Seen well past the station after a train left: on it, though no
        // fix ever put the owner at the station (underground to the platform).
        Phase::Way if gone && here.beyond_station => Some(Phase::Aboard),
        // At the station, then well past it: on a train, whichever it was
        // (one sooner than planned, caught at a run).
        Phase::Station if here.beyond_station => Some(Phase::Aboard),
        _ if near => Some(Phase::Station),
        Phase::Station if !here.fresh => Some(Phase::Station),
        _ => Some(Phase::Way),
    }
}

/// The train boarded at `at`: the last of `catches` to leave by then (a
/// minute's grace either way for the ride's first fix), else the first.
pub fn boarded(catches: &[Catch], at: DateTime<Utc>) -> Option<Catch> {
    catches
        .iter()
        .filter(|c| c.departs <= at + Duration::minutes(1))
        .max_by_key(|c| c.departs)
        .or(catches.first())
        .cloned()
}

/// When a ride on a train the plan does not have began, to look it up in
/// TfL's timetable: when health saw it begin; else, when none of `catches`
/// had left by `now` (the owner ran for a sooner one), the last plan made
/// with the owner at the station. `None`: the plan's train it is.
pub fn ride_began(
    health: Option<&HealthNow>,
    before: Option<&Before>,
    catches: &[Catch],
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    use health_api::v1::Doing;
    let none_left = catches
        .iter()
        .all(|c| c.departs > now + Duration::minutes(1));
    health
        .filter(|h| h.doing == Doing::Train)
        .map(|h| h.since)
        .or_else(|| {
            before
                .filter(|b| none_left && b.phase == Phase::Station)
                .map(|b| b.planned_at)
        })
}

/// The train of `routes` a ride that began at `began` is on: the one leaving
/// nearest then, by the timetable.
pub fn ridden(routes: &[Route], began: DateTime<Utc>) -> Option<Catch> {
    let r = routes
        .iter()
        .min_by_key(|r| (r.first.departs - began).num_seconds().abs())?;
    Some(Catch {
        line: r.first.line_name.clone(),
        towards: None,
        leave_by: r.first.departs,
        departs: r.first.departs,
        arrives: r.arrives,
        changes: u32::try_from(r.changes).unwrap_or(u32::MAX),
        live: false,
    })
}

/// How long the rest of the walk takes, from `to_station_m` of a walk whose
/// whole is `whole_m` and `walk` minutes: the same pace, never less than a
/// fifth or more than a fifth over.
pub fn walk_left(walk: &StationWalk, to_station_m: f64, whole_m: f64) -> Duration {
    let share = if whole_m > 0.0 {
        (to_station_m / whole_m).clamp(0.2, 1.2)
    } else {
        1.0
    };
    Duration::seconds((walk.p80_min * 60.0 * share).round() as i64)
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

/// What the loop keeps between minutes, each way: the day's station and
/// where it is, the walk, and the last plan.
struct Kept {
    station: Option<(String, String, NaiveDate)>,
    station_at: Option<Geo>,
    walk: Option<(StationWalk, DateTime<Utc>)>,
    before: Option<Before>,
    /// The last plan whole, for what an aboard card goes on showing.
    plan: Option<Commute>,
}

async fn kept(pool: &MySqlPool, user: &str, bound: Bound) -> Result<Kept> {
    type KeptRow = (
        Option<String>,
        Option<String>,
        Option<NaiveDate>,
        Option<f64>,
        Option<f64>,
        Option<String>,
        Option<chrono::NaiveDateTime>,
        Option<String>,
        Option<chrono::NaiveDateTime>,
        Option<String>,
        Option<chrono::NaiveDateTime>,
    );
    let row: Option<KeptRow> = sqlx::query_as(
        "SELECT station, station_name, station_day, station_lat, station_lon, walk, walk_at, \
         phase, left_at, plan, planned_at FROM commute WHERE user_id = ? AND bound = ?",
    )
    .bind(user)
    .bind(bound.as_str())
    .fetch_optional(pool)
    .await?;
    let Some((station, name, day, lat, lon, walk, walk_at, phase, left_at, plan, planned_at)) = row
    else {
        return Ok(Kept {
            station: None,
            station_at: None,
            walk: None,
            before: None,
            plan: None,
        });
    };
    let plan: Option<Commute> = plan.and_then(|p| serde_json::from_str(&p).ok());
    let before = phase
        .as_deref()
        .and_then(Phase::parse)
        .zip(planned_at)
        .map(|(phase, at)| Before {
            phase,
            planned_at: at.and_utc(),
            left_at: left_at.map(|t| t.and_utc()),
            first: plan.as_ref().and_then(|p| p.catches.first().cloned()),
        });
    Ok(Kept {
        station: station.zip(name).zip(day).map(|((s, n), d)| (s, n, d)),
        station_at: lat.zip(lon).map(|(lat, lon)| Geo { lat, lon }),
        walk: walk
            .and_then(|w| serde_json::from_str(&w).ok())
            .zip(walk_at.map(|t| t.and_utc())),
        before,
        plan,
    })
}

/// Forgets `bound`'s plan and how far along it was; the day's station and
/// the walk stay.
pub async fn clear(pool: &MySqlPool, user: &str, bound: Bound) -> Result<()> {
    sqlx::query(
        "UPDATE commute SET plan = NULL, planned_at = NULL, phase = NULL, left_at = NULL \
         WHERE user_id = ? AND bound = ?",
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

/// Plans each way whose commute is due or under way; forgets the plan of
/// each that is neither. Returns the way planned, if one was.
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

/// The stop order of each first ride's line and direction, kept for the day.
/// One TfL could not give is left out: its trains are not told apart.
async fn stop_orders(
    app: &AppState,
    tfl: &Tfl<'_>,
    routes: &[Route],
    day: NaiveDate,
) -> StopOrders {
    let mut out = StopOrders::new();
    for r in routes {
        let key = (r.first.line.clone(), r.first.direction.clone());
        if out.contains_key(&key) {
            continue;
        }
        let order = match app.stop_order(&key, day) {
            Some(o) => o,
            None => match tfl.stop_order(&key.0, &key.1).await {
                Ok(o) => {
                    app.keep_stop_order(key.clone(), day, o.clone());
                    o
                }
                Err(e) => {
                    tracing::warn!("TfL's stop order not read: {e:#}");
                    continue;
                }
            },
        };
        out.insert(key, order);
    }
    out
}

async fn plan_one(app: &AppState, user: &str, bound: Bound, now: DateTime<Utc>) -> Result<bool> {
    let from = saved::get(&app.pool, user, bound.from()).await?;
    let to = saved::get(&app.pool, user, bound.to()).await?;
    let (Some(from), Some(to)) = (from, to) else {
        return Ok(false);
    };
    let pos = crate::leave::position(&app.pool, user)
        .await?
        .filter(|p| now - p.taken <= crate::leave::FRESH_NEAR);
    let kept = kept(&app.pool, user, bound).await?;
    let today = now.with_timezone(&London).date_naive();
    let station_at = kept
        .station
        .as_ref()
        .filter(|(_, _, day)| *day == today)
        .and(kept.station_at);
    let health = match &app.cfg.health {
        Some(cfg) => {
            let h = crate::health::Health {
                http: &app.http,
                cfg,
            };
            match h.now().await {
                Ok(n) => n.and_then(|n| {
                    Some(HealthNow {
                        doing: n.doing,
                        since: DateTime::from_timestamp(n.since, 0)?,
                        until: DateTime::from_timestamp(n.until, 0)?,
                    })
                }),
                Err(e) => {
                    tracing::warn!("health's now not read: {e:#}");
                    None
                }
            }
        }
        None => None,
    };
    let here = Here {
        fresh: pos.is_some(),
        at_start: pos.is_some_and(|p| metres(p.at, from.geo()) <= AT_PLACE_M),
        at_end: pos.is_some_and(|p| metres(p.at, to.geo()) <= AT_PLACE_M),
        to_station_m: pos.zip(station_at).map(|(p, s)| metres(p.at, s)),
        seen_at: pos.map(|p| p.taken),
        beyond_station: pos
            .zip(station_at)
            .is_some_and(|(p, s)| metres(p.at, from.geo()) > metres(s, from.geo()) + BEYOND_M),
        health,
    };
    let Some(now_phase) = phase(kept.before.as_ref(), here, due(bound, now), now) else {
        clear(&app.pool, user, bound).await?;
        return Ok(false);
    };
    // Left when first not at the start.
    let left_at = match now_phase {
        Phase::Start => None,
        _ => Some(kept.before.as_ref().and_then(|b| b.left_at).unwrap_or(now)),
    };

    // Aboard: the train is chosen; the card goes on saying when it arrives.
    if now_phase == Phase::Aboard {
        let Some(mut plan) = kept.plan.clone() else {
            clear(&app.pool, user, bound).await?;
            return Ok(false);
        };
        if plan.phase != Phase::Aboard {
            // The train boarded: the one from the day's station nearest when
            // the ride began, as TfL times it (the plan's trains may all be
            // later: it was made from a fix already aboard, or the owner ran
            // for one it had given up). Else the last of the plan's to have
            // left by now.
            let began = ride_began(
                here.health.as_ref(),
                kept.before.as_ref(),
                &plan.catches,
                now,
            );
            let from_station = match (began, &kept.station) {
                (Some(began), Some((stop, _, _))) => {
                    let tfl = Tfl {
                        http: &app.http,
                        base: &app.cfg.tfl_base_url,
                    };
                    let around = began - Duration::minutes(3);
                    match tfl.plan(stop, &latlon(to.geo()), around).await {
                        Ok(routes) => ridden(&routes, began),
                        Err(e) => {
                            tracing::warn!("the train boarded not looked up: {e:#}");
                            None
                        }
                    }
                }
                _ => None,
            };
            plan.catches = from_station
                .or_else(|| boarded(&plan.catches, began.unwrap_or(now)))
                .into_iter()
                .collect();
            plan.phase = Phase::Aboard;
        }
        plan.planned_at = now;
        sqlx::query(
            "UPDATE commute SET phase = ?, left_at = ?, plan = ?, planned_at = ? \
             WHERE user_id = ? AND bound = ?",
        )
        .bind(Phase::Aboard.as_str())
        .bind(left_at.map(|t| t.naive_utc()))
        .bind(serde_json::to_string(&plan)?)
        .bind(now.naive_utc())
        .bind(user)
        .bind(bound.as_str())
        .execute(&app.pool)
        .await?;
        return Ok(true);
    }

    let tfl = Tfl {
        http: &app.http,
        base: &app.cfg.tfl_base_url,
    };
    // The day's station, from the planner's way from the start; its walk
    // stands in until health has measured the owner's own.
    let mut planner_walk = None;
    let (station, station_name, station_at) = match (&kept.station, station_at) {
        // Kept for today, and where it is known (a station kept before its
        // position was is looked up again).
        (Some((s, n, day)), Some(at)) if *day == today => (s.clone(), n.clone(), Some(at)),
        _ => {
            let ways = tfl
                .plan(&latlon(from.geo()), &latlon(to.geo()), now)
                .await?;
            let Some(first) = ways.first() else {
                return Ok(false);
            };
            planner_walk = Some(first.walk_before);
            (
                first.first.stop.clone(),
                first.first.stop_name.clone(),
                first.first.at,
            )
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

    // When the owner can be on the platform: from the start, ready first
    // (no leave-by sooner than `READY` from now) and the whole walk; on the
    // way, the rest of it; at the station, its door to the platform.
    let on_platform = now
        + match now_phase {
            Phase::Start => READY + Duration::seconds((walk.p80_min * 60.0).round() as i64),
            Phase::Way => match (here.to_station_m, station_at) {
                (Some(m), Some(s)) => walk_left(&walk, m, metres(from.geo(), s)),
                _ => TO_PLATFORM,
            },
            Phase::Station | Phase::Aboard => TO_PLATFORM,
        };
    let routes = tfl.plan(&station, &latlon(to.geo()), on_platform).await?;
    let arrivals = tfl.arrivals(&station).await?;
    let mut lines: Vec<String> = routes.iter().map(|r| r.first.line.clone()).collect();
    lines.sort();
    lines.dedup();
    let troubles = tfl.troubles(&lines).await?;
    let orders = stop_orders(app, &tfl, &routes, today).await;
    let commute = Commute {
        bound,
        phase: now_phase,
        station: station_name.clone(),
        walk: walk.clone(),
        catches: catches(&routes, &arrivals, &orders, on_platform, &walk),
        troubles,
        planned_at: now,
    };
    sqlx::query(
        "REPLACE INTO commute (user_id, bound, station, station_name, station_day, station_lat, \
         station_lon, walk, walk_at, phase, left_at, plan, planned_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user)
    .bind(bound.as_str())
    .bind(&station)
    .bind(&station_name)
    .bind(today)
    .bind(station_at.map(|g| g.lat))
    .bind(station_at.map(|g| g.lon))
    .bind(serde_json::to_string(&walk)?)
    .bind(walk_at.naive_utc())
    .bind(now_phase.as_str())
    .bind(left_at.map(|t| t.naive_utc()))
    .bind(serde_json::to_string(&commute)?)
    .bind(now.naive_utc())
    .execute(&app.pool)
    .await?;
    Ok(true)
}
