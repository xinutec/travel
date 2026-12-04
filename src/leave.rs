//! When to leave for a journey's first train, from where the owner last was
//! (OwnTracks, `routes/position.rs`) to arrive at the station by its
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

use crate::itinerary::{Geo, Leg};
use crate::state::AppState;
use crate::status::transitous::{Transitous, metres};

/// How long before "be there by" planning starts.
const AHEAD: Duration = Duration::hours(3);
/// How often a plan is made again while it is near.
const AGAIN: Duration = Duration::minutes(10);
/// A position older than this says too little about where the owner is now.
const FRESH: Duration = Duration::minutes(30);
/// Within this of the station, the owner is there: nothing to plan.
const THERE_M: f64 = 300.0;
/// A leg is a journey's first unless an earlier leg ends this soon before it.
const JOURNEY_GAP: Duration = Duration::hours(6);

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
    /// The first ride, or none when the way is on foot.
    pub ride: Option<FirstRide>,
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

/// The latest way to set off that still arrives by `by`: of Transitous's
/// itineraries and its walk-only answer, the one that starts last. A cancelled
/// ride is no way.
pub fn pick(
    plan: &Value,
    by: DateTime<Utc>,
    planned_at: DateTime<Utc>,
    position_at: DateTime<Utc>,
) -> Option<Leave> {
    let ways = ["itineraries", "direct"]
        .iter()
        .filter_map(|k| plan.get(*k)?.as_array())
        .flatten();
    ways.filter_map(|it| {
        let start = instant(it.get("startTime")?)?;
        let end = instant(it.get("endTime")?)?;
        let legs = it.get("legs")?.as_array()?;
        let cancelled = legs
            .iter()
            .any(|l| l.get("cancelled").and_then(Value::as_bool) == Some(true));
        (end <= by && !cancelled).then(|| (start, legs.iter().find_map(ride)))
    })
    // Latest start; on a tie, the one with a ride (walking is the fallback).
    .max_by_key(|(start, ride)| (*start, ride.is_some()))
    .map(|(at, ride)| Leave {
        at,
        ride,
        planned_at,
        position_at,
    })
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

/// Whether a plan for a leg due at `by` should be made now, `last` being when
/// the previous one was.
pub fn due(by: DateTime<Utc>, last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    now < by && now >= by - AHEAD && last.is_none_or(|l| now - l >= AGAIN)
}

/// Plans the way to each journey's first station that is near, from the
/// owner's last position. Returns how many were planned.
pub async fn plan_due(app: &AppState, user: &str, now: DateTime<Utc>) -> Result<usize> {
    let row: Option<(f64, f64, NaiveDateTime)> =
        sqlx::query_as("SELECT lat, lon, taken_at FROM last_position WHERE user_id = ?")
            .bind(user)
            .fetch_optional(&app.pool)
            .await?;
    let Some((lat, lon, taken)) = row else {
        return Ok(0);
    };
    let (here, taken) = (Geo { lat, lon }, taken.and_utc());
    if now - taken > FRESH {
        return Ok(0);
    }
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let legs = crate::trips::itinerary(&app.pool, user).await?;
    let planned: HashMap<String, NaiveDateTime> =
        sqlx::query_as("SELECT leg_key, planned_at FROM leg_leave WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.pool)
            .await?
            .into_iter()
            .collect();
    let mut done = 0;
    for leg in firsts(&legs) {
        let (Some(key), Some(by), Some(from)) =
            (leg.key(), leg.be_there.as_ref(), leg.from.as_ref())
        else {
            continue;
        };
        let last = planned.get(&key).map(|t| t.and_utc());
        if leg.cancelled || !due(by.utc, last, now) {
            continue;
        }
        let Some(station) = client.boarding(from).await? else {
            continue;
        };
        let plan = if metres(here, station) <= THERE_M {
            None
        } else {
            let ways = client.plan(here, station, by.utc).await?;
            pick(&ways, by.utc, now, taken)
        };
        // There already, or no way arrives in time, is stored as no plan: an
        // old plan would mislead, and asking again every minute is not fair use.
        let json = plan.as_ref().map(serde_json::to_string).transpose()?;
        sqlx::query(
            "INSERT INTO leg_leave (user_id, leg_key, plan, planned_at) VALUES (?, ?, ?, ?) \
             ON DUPLICATE KEY UPDATE plan = VALUES(plan), planned_at = VALUES(planned_at)",
        )
        .bind(user)
        .bind(&key)
        .bind(json)
        .bind(now.naive_utc())
        .execute(&app.pool)
        .await?;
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
    let told: HashMap<String, Option<NaiveDateTime>> =
        sqlx::query_as("SELECT leg_key, told_for FROM leg_leave WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.pool)
            .await?
            .into_iter()
            .collect();
    let mut sent = 0;
    for leg in crate::trips::itinerary(&app.pool, user).await? {
        let (Some(key), Some(plan), Some(by)) = (leg.key(), &leg.leave, &leg.be_there) else {
            continue;
        };
        let before = told.get(&key).copied().flatten().map(|t| t.and_utc());
        let Some(alert) = crate::alerts::leave_now(&leg, plan, by, before, now) else {
            continue;
        };
        to.send(&alert).await?;
        sqlx::query("UPDATE leg_leave SET told_for = ? WHERE user_id = ? AND leg_key = ?")
            .bind(plan.at.naive_utc())
            .bind(user)
            .bind(&key)
            .execute(&app.pool)
            .await?;
        sent += 1;
    }
    Ok(sent)
}
