//! The way home after a journey's last train, to the home set in Settings
//! (`home.rs`): planned on board from the station it arrives at, then from
//! where the owner is once they are off it, until they are home.

use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use sqlx::MySqlPool;

use crate::history::{self, Entry};
use crate::itinerary::{Geo, Kind, Leg};
use crate::leave::{FRESH_NEAR, JOURNEY_GAP, Leave, Position, THERE_M, arrives, pick_soonest};
use crate::state::AppState;
use crate::status::transitous::{Transitous, metres};

/// How often the way home is planned again.
const AGAIN: Duration = Duration::minutes(10);
/// How long after the train arrives the way home is still worth planning.
pub const AFTER: Duration = Duration::hours(3);
/// From the train to the station's door.
const OFF_THE_TRAIN: Duration = Duration::minutes(5);

/// The legs that end a journey: a train, bus or flight with no other leg
/// starting within [`JOURNEY_GAP`] after it arrives.
pub fn lasts(legs: &[Leg]) -> Vec<&Leg> {
    legs.iter()
        .filter(|l| matches!(l.kind, Kind::Train | Kind::Bus | Kind::Flight) && !l.cancelled)
        .filter(|l| {
            let Some(end) = arrives(l) else { return false };
            !legs.iter().any(|o| {
                !std::ptr::eq(*l, o)
                    && !o.cancelled
                    && o.starts
                        .instant()
                        .is_some_and(|s| s >= end && s - end < JOURNEY_GAP)
            })
        })
        .collect()
}

/// Whether the way home after `leg` should be planned now, `last` being when
/// it was: from its departure until [`AFTER`] its arrival, every [`AGAIN`].
pub fn due(leg: &Leg, last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    let (Some(dep), Some(end)) = (leg.starts.instant(), arrives(leg)) else {
        return false;
    };
    now >= dep && now < end + AFTER && last.is_none_or(|l| now - l >= AGAIN)
}

/// Where and when the way home starts: on board, the station it arrives at,
/// once off the train; after it, where the owner is, now, when known.
pub fn start(
    leg: &Leg,
    pos: Option<Position>,
    now: DateTime<Utc>,
) -> Option<(Geo, DateTime<Utc>, DateTime<Utc>)> {
    let end = arrives(leg)?;
    match pos {
        Some(p) if now >= end && now - p.taken <= FRESH_NEAR => Some((p.at, now, p.taken)),
        _ => {
            let station = leg.to.as_ref()?.geo?;
            Some((station, (end + OFF_THE_TRAIN).max(now), now))
        }
    }
}

pub async fn stored(pool: &MySqlPool, user: &str) -> Result<HashMap<String, Leave>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT leg_key, plan FROM leg_home WHERE user_id = ? AND plan IS NOT NULL")
            .bind(user)
            .fetch_all(pool)
            .await?;
    rows.into_iter()
        .map(|(k, j)| {
            let l = serde_json::from_str(&j).with_context(|| format!("stored way home of {k}"))?;
            Ok((k, l))
        })
        .collect()
}

/// Plans the way home after each journey's last leg that is due.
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
    let Some(home) = crate::saved::get(&app.pool, user, crate::saved::Role::Home).await? else {
        return Ok(0);
    };
    let home = home.geo();
    let pos = crate::leave::position(&app.pool, user).await?;
    let planned: HashMap<String, NaiveDateTime> =
        sqlx::query_as("SELECT leg_key, planned_at FROM leg_home WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.pool)
            .await?
            .into_iter()
            .collect();
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let mut done = 0;
    for leg in lasts(legs) {
        let Some(key) = leg.key() else { continue };
        if !due(leg, planned.get(&key).map(|t| t.and_utc()), now) {
            continue;
        }
        let Some((from, at, as_of)) = start(leg, pos, now) else {
            continue;
        };
        // Home already: nothing to plan.
        let plan = if metres(from, home) <= THERE_M {
            None
        } else {
            let ways = client.plan_from(from, home, at).await?;
            pick_soonest(&ways, at - Duration::minutes(1), now, as_of)
        };
        let entry = Entry::Homeward {
            leg: &key,
            plan: plan.as_ref(),
        };
        history::add(&app.pool, user, now, &entry).await;
        sqlx::query(
            "INSERT INTO leg_home (user_id, leg_key, plan, planned_at) VALUES (?, ?, ?, ?) \
             ON DUPLICATE KEY UPDATE plan = VALUES(plan), planned_at = VALUES(planned_at)",
        )
        .bind(user)
        .bind(&key)
        .bind(plan.as_ref().map(serde_json::to_string).transpose()?)
        .bind(now.naive_utc())
        .execute(&app.pool)
        .await?;
        done += 1;
    }
    Ok(done)
}
