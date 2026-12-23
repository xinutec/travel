//! When to leave for a journey's first train, from where the owner last was
//! (OwnTracks, read from health by `health.rs`) to arrive at the station by its
//! "be there by" (`be_there.rs`), as Transitous plans it.
//!
//! The plan keeps the leave time and the first ride, never the position.

use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::MySqlPool;
use ts_rs::TS;

use crate::history::{self, Entry};
use crate::itinerary::{Geo, Leg};
use crate::state::AppState;
use crate::status::transitous::{Transitous, metres};

/// Planning starts the day before, hourly; from [`NEAR`], every ten minutes.
const DAY_BEFORE: Duration = Duration::hours(24);
const NEAR: Duration = Duration::hours(3);
const AGAIN_FAR: Duration = Duration::hours(1);
const AGAIN_NEAR: Duration = Duration::minutes(10);
/// How old a position may be and still say where the owner sets off from:
/// near the time, recent; the day before, where they are this evening will
/// do (OwnTracks reports only hourly at night).
pub const FRESH_NEAR: Duration = Duration::minutes(30);
const FRESH_FAR: Duration = Duration::hours(2);
/// From the station's door to the train, where the operator advises nothing.
const PLATFORM: Duration = Duration::minutes(10);
/// Within this of the station, the owner is there: nothing to plan.
pub(crate) const THERE_M: f64 = 300.0;
/// A leg is a journey's first unless an earlier leg ends this soon before it.
pub(crate) const JOURNEY_GAP: Duration = Duration::hours(6);

/// The first ride of the way to the station.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FirstRide {
    /// "Tram 2", "S8": the mode in words and the line.
    pub line: String,
    /// Where it is boarded.
    pub from: String,
    #[ts(type = "string")]
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Leave {
    /// When to set off.
    #[ts(type = "string")]
    pub at: DateTime<Utc>,
    /// When it gets to the station.
    #[serde(default)]
    #[ts(type = "string | null")]
    pub arrives: Option<DateTime<Utc>>,
    /// The first ride, or none when the way is on foot.
    pub ride: Option<FirstRide>,
    /// The rides after the first, by line: where it changes.
    #[serde(default)]
    pub then: Vec<String>,
    /// When to set off by car instead, and when it gets there: the drive
    /// alone, no parking or dropping off.
    #[serde(default)]
    #[ts(type = "string | null")]
    pub by_car: Option<DateTime<Utc>>,
    #[serde(default)]
    #[ts(type = "string | null")]
    pub car_arrives: Option<DateTime<Utc>>,
    /// Until when it is worth showing (the way home: three hours after the
    /// train arrives); the card shows it until then, set by the server.
    #[serde(default)]
    #[ts(type = "string | null")]
    pub until: Option<DateTime<Utc>>,
    /// When it was planned, and how old the position was then: a plan is as
    /// good as where it started.
    #[ts(type = "string")]
    pub planned_at: DateTime<Utc>,
    #[ts(type = "string")]
    pub position_at: DateTime<Utc>,
}

fn instant(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// How Transitous says a leg is travelled (MOTIS's `Mode`), read once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Mode {
    Walk,
    Bike,
    Car,
    Rental,
    Tram,
    Subway,
    Bus,
    Coach,
    Ferry,
    Funicular,
    AerialLift,
    /// Every kind of train.
    #[serde(other)]
    Rail,
}

impl Mode {
    /// The mode in words, or `None` for a leg that is no ride.
    fn word(self) -> Option<&'static str> {
        match self {
            Mode::Walk | Mode::Bike | Mode::Car | Mode::Rental => None,
            Mode::Tram => Some("Tram"),
            Mode::Subway => Some("Metro"),
            Mode::Bus | Mode::Coach => Some("Bus"),
            Mode::Ferry => Some("Ferry"),
            Mode::Funicular | Mode::AerialLift => Some("Lift"),
            Mode::Rail => Some("Train"),
        }
    }
}

fn is_car(leg: &Value) -> bool {
    leg.get("mode")
        .and_then(|m| Mode::deserialize(m).ok())
        .is_some_and(|m| m == Mode::Car)
}

fn ride(leg: &Value) -> Option<FirstRide> {
    let word = Mode::deserialize(leg.get("mode")?).ok()?.word()?;
    let name = leg
        .get("routeShortName")
        .or_else(|| leg.get("displayName"))
        .and_then(Value::as_str)
        .unwrap_or("");
    // An S-Bahn line already says what it is.
    let line = if name.is_empty() {
        word.to_string()
    } else if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("{word} {name}")
    } else {
        name.to_string()
    };
    Some(FirstRide {
        line,
        from: leg.pointer("/from/name")?.as_str()?.to_string(),
        at: instant(leg.get("startTime")?)?,
    })
}

/// When to be at the station for the plan: "be there by", or where nothing
/// is advised and that is the departure itself, [`PLATFORM`] before it.
pub fn target(by: &crate::be_there::BeThere) -> DateTime<Utc> {
    match by.source {
        crate::be_there::Source::Departure => by.utc - PLATFORM,
        _ => by.utc,
    }
}

/// A delay moves the plan only past this: delays change, and a train that is
/// 20 minutes late may make up 15.
const DELAY_MOVES: Duration = Duration::hours(1);

/// How far the plan moves for `leg`'s delay: all of it once the departure is
/// more than [`DELAY_MOVES`] late, else nothing.
pub fn delay_moves(leg: &Leg) -> Duration {
    let late = leg
        .status
        .as_ref()
        .and_then(|s| s.departure.as_ref())
        .and_then(|d| Some(d.expected? - d.scheduled))
        .unwrap_or_else(Duration::zero);
    if late > DELAY_MOVES {
        late
    } else {
        Duration::zero()
    }
}

/// One way in a Transitous plan answer.
struct Way {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    car: bool,
    rides: Vec<FirstRide>,
}

/// The ways in a plan answer, its itineraries and its direct ones; a way with
/// a cancelled ride is none.
fn ways(plan: &Value) -> Vec<Way> {
    ["itineraries", "direct"]
        .iter()
        .filter_map(|k| plan.get(*k)?.as_array())
        .flatten()
        .filter_map(|it| {
            let legs = it.get("legs")?.as_array()?;
            // Only a ride can be cancelled: Transitous marks walks between
            // two rides `cancelled` too, which says nothing about the way.
            let cancelled = legs.iter().any(|l| {
                ride(l).is_some() && l.get("cancelled").and_then(Value::as_bool) == Some(true)
            });
            (!cancelled).then_some(())?;
            Some(Way {
                start: instant(it.get("startTime")?)?,
                end: instant(it.get("endTime")?)?,
                car: legs.iter().any(is_car),
                rides: legs.iter().filter_map(ride).collect(),
            })
        })
        .collect()
}

/// A plan from the chosen way and drive.
fn leave_by(
    way: Way,
    drive: Option<&Way>,
    planned_at: DateTime<Utc>,
    position_at: DateTime<Utc>,
) -> Leave {
    let mut rides = way.rides.into_iter();
    Leave {
        at: way.start,
        arrives: Some(way.end),
        ride: rides.next(),
        then: rides.map(|r| r.line).collect(),
        by_car: drive.map(|d| d.start),
        car_arrives: drive.map(|d| d.end),
        until: None,
        planned_at,
        position_at,
    }
}

/// The latest way to set off that still arrives by `by`: of Transitous's
/// itineraries and its walk-only answer, the one that starts last; and apart
/// from it, the latest drive.
pub fn pick(
    plan: &Value,
    by: DateTime<Utc>,
    planned_at: DateTime<Utc>,
    position_at: DateTime<Utc>,
) -> Option<Leave> {
    let ways: Vec<Way> = ways(plan).into_iter().filter(|w| w.end <= by).collect();
    let drive = ways.iter().filter(|w| w.car).max_by_key(|w| w.start);
    let way = ways
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.car)
        // Latest start; on a tie, the one with a ride (walking is the fallback).
        .max_by_key(|(_, w)| (w.start, !w.rides.is_empty()))
        .map(|(i, _)| i)?;
    let drive = drive.map(|d| Way {
        rides: Vec::new(),
        ..*d
    });
    let mut ways = ways;
    Some(leave_by(
        ways.swap_remove(way),
        drive.as_ref(),
        planned_at,
        position_at,
    ))
}

/// How much sooner a way with more changes must arrive to be preferred.
const CHANGES_WORTH: Duration = Duration::minutes(5);

/// The way that arrives first, of those setting off from `after`: a way with
/// fewer rides wins unless another arrives [`CHANGES_WORTH`] sooner. Apart
/// from it, the first drive. For the way home after the last train.
pub fn pick_soonest(
    plan: &Value,
    after: DateTime<Utc>,
    planned_at: DateTime<Utc>,
    position_at: DateTime<Utc>,
) -> Option<Leave> {
    let ways: Vec<Way> = ways(plan)
        .into_iter()
        .filter(|w| w.start >= after)
        .collect();
    let drive = ways
        .iter()
        .filter(|w| w.car)
        .min_by_key(|w| w.end)
        .map(|d| Way {
            rides: Vec::new(),
            ..*d
        });
    let first = ways.iter().filter(|w| !w.car).map(|w| w.end).min()?;
    let way = ways
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.car && w.end <= first + CHANGES_WORTH)
        .min_by_key(|(_, w)| (w.rides.len(), w.end))
        .map(|(i, _)| i)?;
    let mut ways = ways;
    Some(leave_by(
        ways.swap_remove(way),
        drive.as_ref(),
        planned_at,
        position_at,
    ))
}

/// The stored plans, by leg key.
pub async fn stored(pool: &MySqlPool, user: &str) -> Result<HashMap<String, Leave>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT leg_key, plan FROM leg_leave WHERE user_id = ? AND plan IS NOT NULL",
    )
    .bind(user)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(k, j)| {
            let l = serde_json::from_str(&j).with_context(|| format!("stored leave of {k}"))?;
            Ok((k, l))
        })
        .collect()
}

/// The legs that start a journey: no earlier leg ends within [`JOURNEY_GAP`]
/// before them. A connection is made from the train, not from home.
pub fn firsts(legs: &[Leg]) -> Vec<&Leg> {
    legs.iter()
        .filter(|l| {
            let Some(start) = l.starts.instant() else {
                return false;
            };
            !legs.iter().any(|o| {
                !o.cancelled
                    && o.ends
                        .instant()
                        .is_some_and(|e| e <= start && start - e < JOURNEY_GAP)
            })
        })
        .collect()
}

/// The legs to plan the way to, now: a journey's first ([`firsts`]), and a
/// connection once the train before it has arrived, as the owner may have
/// left the station meanwhile (a café in Paris between two trains).
pub fn plannable(legs: &[Leg], now: DateTime<Utc>) -> Vec<&Leg> {
    let firsts = firsts(legs);
    legs.iter()
        .filter(|l| {
            if firsts.iter().any(|f| std::ptr::eq(*f, *l)) {
                return true;
            }
            let Some(start) = l.starts.instant() else {
                return false;
            };
            // Every earlier leg ending within the journey gap has arrived.
            legs.iter()
                .filter(|o| !o.cancelled && o.starts.instant().is_some_and(|s| s < start))
                .filter_map(arrives)
                .filter(|e| *e <= start && start - *e < JOURNEY_GAP)
                .all(|e| e <= now)
        })
        .collect()
}

/// When a leg arrives: as expected, else as booked.
pub fn arrives(leg: &Leg) -> Option<DateTime<Utc>> {
    leg.status
        .as_ref()
        .and_then(|s| s.arrival.as_ref())
        .map(|c| c.expected.unwrap_or(c.scheduled))
        .or_else(|| leg.ends.instant())
}

/// Whether a plan for a leg due at `by` should be made now, `last` being when
/// the previous one was.
pub fn due(by: DateTime<Utc>, last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    let again = if now >= by - NEAR {
        AGAIN_NEAR
    } else {
        AGAIN_FAR
    };
    now < by && now >= by - DAY_BEFORE && last.is_none_or(|l| now - l >= again)
}

/// Whether a position taken at `taken` still says where the owner sets off
/// from, for a plan due at `by`.
pub fn fresh(by: DateTime<Utc>, taken: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - taken
        <= if now >= by - NEAR {
            FRESH_NEAR
        } else {
            FRESH_FAR
        }
}

/// Keeps a leg's plan; none is "planned, and nothing to say".
async fn keep(
    pool: &MySqlPool,
    user: &str,
    key: &str,
    plan: Option<&Leave>,
    now: DateTime<Utc>,
) -> Result<()> {
    history::add(pool, user, now, &Entry::Leave { leg: key, plan }).await;
    sqlx::query(
        "INSERT INTO leg_leave (user_id, leg_key, plan, planned_at) VALUES (?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE plan = VALUES(plan), planned_at = VALUES(planned_at)",
    )
    .bind(user)
    .bind(key)
    .bind(plan.map(serde_json::to_string).transpose()?)
    .bind(now.naive_utc())
    .execute(pool)
    .await?;
    Ok(())
}

/// Where the owner last was (OwnTracks, read from health by `health.rs`),
/// and when.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub at: Geo,
    pub taken: DateTime<Utc>,
}

pub async fn position(pool: &MySqlPool, user: &str) -> Result<Option<Position>> {
    let row: Option<(f64, f64, NaiveDateTime)> =
        sqlx::query_as("SELECT lat, lon, taken_at FROM last_position WHERE user_id = ?")
            .bind(user)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(lat, lon, taken)| Position {
        at: Geo { lat, lon },
        taken: taken.and_utc(),
    }))
}

/// Keeps `pos` as `user`'s position unless a newer one is kept already: a
/// late fix (OwnTracks re-sends its queue) never replaces a newer one.
pub async fn store_position(
    pool: &MySqlPool,
    user: &str,
    pos: Position,
    accuracy_m: Option<f64>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO last_position (user_id, lat, lon, taken_at, accuracy) VALUES (?, ?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE \
           lat = IF(VALUES(taken_at) >= taken_at, VALUES(lat), lat), \
           lon = IF(VALUES(taken_at) >= taken_at, VALUES(lon), lon), \
           accuracy = IF(VALUES(taken_at) >= taken_at, VALUES(accuracy), accuracy), \
           taken_at = GREATEST(taken_at, VALUES(taken_at))",
    )
    .bind(user)
    .bind(pos.at.lat)
    .bind(pos.at.lon)
    .bind(pos.taken.naive_utc())
    .bind(accuracy_m)
    .execute(pool)
    .await?;
    Ok(())
}

/// Whether the owner is at `leg`'s boarding station now: a fresh position
/// within [`THERE_M`] of it, before the train has left. When so, the time of
/// that position, so a copy kept offline can tell how old the answer is.
pub fn here(leg: &Leg, pos: Option<Position>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let pos = pos?;
    let station = leg.from.as_ref()?.geo?;
    let leaves = leg.starts.instant()? + delay_moves(leg);
    (metres(pos.at, station) <= THERE_M && now - pos.taken <= FRESH_NEAR && now < leaves)
        .then_some(pos.taken)
}

/// Plans the way to each journey's first station that is near, from the
/// owner's last position. Returns how many were planned.
pub async fn plan_due(app: &AppState, user: &str, now: DateTime<Utc>) -> Result<usize> {
    let legs = crate::trips::itinerary(&app.pool, user).await?;
    plan_due_with(app, user, now, &legs).await
}

/// [`plan_due`] over an itinerary already built: the minute loop builds
/// one per tick for all its steps.
pub async fn plan_due_with(
    app: &AppState,
    user: &str,
    now: DateTime<Utc>,
    legs: &[crate::itinerary::Leg],
) -> Result<usize> {
    let Some(pos) = position(&app.pool, user).await? else {
        return Ok(0);
    };
    let (here_at, taken) = (pos.at, pos.taken);
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let planned: HashMap<String, NaiveDateTime> =
        sqlx::query_as("SELECT leg_key, planned_at FROM leg_leave WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.pool)
            .await?
            .into_iter()
            .collect();
    let mut done = 0;
    for leg in plannable(legs, now) {
        let (Some(key), Some(by), Some(from)) =
            (leg.key(), leg.be_there.as_ref(), leg.from.as_ref())
        else {
            continue;
        };
        let last = planned.get(&key).map(|t| t.and_utc());
        let by = target(by) + delay_moves(leg);
        // At the station, up to the train itself: a plan still shown is
        // cleared, even once planning has stopped.
        if here(leg, Some(pos), now).is_some() && leg.leave.is_some() {
            keep(&app.pool, user, &key, None, now).await?;
            done += 1;
            continue;
        }
        if leg.cancelled || !due(by, last, now) || !fresh(by, taken, now) {
            continue;
        }
        let Some(station) = client.boarding(from).await? else {
            continue;
        };
        let plan = if metres(here_at, station) <= THERE_M {
            None
        } else {
            let ways = client.plan(here_at, station, by).await?;
            pick(&ways, by, now, taken)
        };
        // There already, or no way arrives in time, is stored as no plan: an
        // old plan would mislead, and asking again every minute is not fair use.
        keep(&app.pool, user, &key, plan.as_ref(), now).await?;
        done += 1;
    }
    Ok(done)
}

/// Tells the owner it is time to leave, for each planned journey where it is
/// (`alerts::leave_now`), and records the leave time told. A failed message is
/// not recorded: the next minute tries again.
pub async fn tell_due(
    app: &AppState,
    to: &crate::alerts::Ntfy<'_>,
    user: &str,
    now: DateTime<Utc>,
) -> Result<usize> {
    let legs = crate::trips::itinerary(&app.pool, user).await?;
    tell_due_with(app, to, user, now, &legs).await
}

/// [`tell_due`] over an itinerary already built.
pub async fn tell_due_with(
    app: &AppState,
    to: &crate::alerts::Ntfy<'_>,
    user: &str,
    now: DateTime<Utc>,
    legs: &[Leg],
) -> Result<usize> {
    let told: HashMap<String, Option<NaiveDateTime>> =
        sqlx::query_as("SELECT leg_key, told_for FROM leg_leave WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.pool)
            .await?
            .into_iter()
            .collect();
    let mut sent = 0;
    for leg in legs {
        let (Some(key), Some(plan), Some(by)) = (leg.key(), &leg.leave, &leg.be_there) else {
            continue;
        };
        let before = told.get(&key).copied().flatten().map(|t| t.and_utc());
        let Some((alert, told)) = crate::alerts::leave_now(leg, plan, by, before, now) else {
            continue;
        };
        to.send(&alert).await?;
        let entry = Entry::Alert {
            leg: &key,
            alert: &alert,
        };
        history::add(&app.pool, user, now, &entry).await;
        sqlx::query("UPDATE leg_leave SET told_for = ? WHERE user_id = ? AND leg_key = ?")
            .bind(told.map(|t| t.naive_utc()))
            .bind(user)
            .bind(&key)
            .execute(&app.pool)
            .await?;
        sent += 1;
    }
    Ok(sent)
}
