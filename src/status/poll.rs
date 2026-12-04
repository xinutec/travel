//! When to look a train up, and the loop that does it (docs/design/status.md).
//!
//! From a day before departure, hourly: platforms and cancellations. From
//! three hours before until it has arrived, every two minutes. Never after.
//! A few calls per train: fair use of a community-run service.

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use sqlx::MySqlPool;

use super::Status;
use super::transitous::{Run, Transitous};
use crate::alerts::{Ntfy, Told, changes};
use crate::itinerary::Leg;
use crate::state::AppState;

const NEAR: Duration = Duration::hours(3);
const AHEAD: Duration = Duration::hours(24);
/// After the expected arrival, how long a status is still worth reading.
const AFTER: Duration = Duration::minutes(30);
const OFTEN: Duration = Duration::minutes(2);
const HOURLY: Duration = Duration::hours(1);

/// When the leg will be over: the expected arrival, else the booked one,
/// else half a day after it leaves.
fn ends(leg: &Leg, dep: DateTime<Utc>) -> DateTime<Utc> {
    leg.status
        .as_ref()
        .and_then(|s| s.arrival.as_ref())
        .map(|c| c.expected.unwrap_or(c.scheduled))
        .or_else(|| leg.ends.instant())
        .unwrap_or(dep + Duration::hours(12))
}

/// Whether `leg` is due a look-up, `last` being the previous one.
pub fn due(leg: &Leg, last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    if leg.key().is_none() {
        return false;
    }
    let Some(dep) = leg.starts.instant() else {
        return false;
    };
    if now > ends(leg, dep) + AFTER {
        return false;
    }
    let every = if now >= dep - NEAR {
        OFTEN
    } else if now >= dep - AHEAD {
        HOURLY
    } else {
        return false;
    };
    last.is_none_or(|l| now - l >= every)
}

struct Row {
    run: Option<Run>,
    checked_at: DateTime<Utc>,
}

async fn row(pool: &MySqlPool, user: &str, key: &str) -> Result<Option<Row>> {
    let r: Option<(Option<String>, Option<String>, NaiveDateTime)> = sqlx::query_as(
        "SELECT trip_id, stop_id, checked_at FROM leg_status WHERE user_id = ? AND leg_key = ?",
    )
    .bind(user)
    .bind(key)
    .fetch_optional(pool)
    .await?;
    Ok(r.map(|(trip, stop, at)| Row {
        run: trip.map(|trip_id| Run {
            trip_id,
            stop_id: stop.unwrap_or_default(),
        }),
        checked_at: at.and_utc(),
    }))
}

/// Records a look-up. A failed one keeps the status already there.
async fn record(
    pool: &MySqlPool,
    user: &str,
    key: &str,
    run: Option<&Run>,
    found: &Result<Option<Status>>,
    now: DateTime<Utc>,
) -> Result<()> {
    let (status, error) = match found {
        Ok(Some(s)) => (Some(serde_json::to_string(s)?), None),
        Ok(None) => (None, None),
        Err(e) => (None, Some(format!("{e:#}"))),
    };
    sqlx::query(
        "INSERT INTO leg_status (user_id, leg_key, trip_id, stop_id, status, checked_at, error) \
         VALUES (?, ?, ?, ?, ?, ?, ?) ON DUPLICATE KEY UPDATE \
         trip_id = VALUES(trip_id), stop_id = VALUES(stop_id), \
         status = IF(VALUES(error) IS NULL, VALUES(status), status), \
         checked_at = VALUES(checked_at), error = VALUES(error)",
    )
    .bind(user)
    .bind(key)
    .bind(run.map(|r| r.trip_id.as_str()))
    .bind(run.map(|r| r.stop_id.as_str()))
    .bind(status)
    .bind(now.naive_utc())
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

/// Looks up one leg: the run first if it is not known yet, then its status.
async fn look_up(
    client: &Transitous<'_>,
    known: Option<Run>,
    leg: &Leg,
) -> (Option<Run>, Result<Option<Status>>) {
    let run = match known {
        Some(r) => r,
        None => match client.find(leg).await {
            Ok(Some(r)) => r,
            Ok(None) => return (None, Ok(None)),
            Err(e) => return (None, Err(e)),
        },
    };
    let status = client.follow(&run, leg).await;
    (Some(run), status)
}

/// One pass over the owner's trains; returns how many were looked up.
pub async fn once(app: &AppState, user: &str, now: DateTime<Utc>) -> Result<usize> {
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let mut done = 0;
    for leg in crate::trips::itinerary(&app.pool, user).await? {
        let Some(key) = leg.key() else { continue };
        let prev = row(&app.pool, user, &key).await?;
        if !due(&leg, prev.as_ref().map(|r| r.checked_at), now) {
            continue;
        }
        let (run, found) = look_up(&client, prev.and_then(|r| r.run), &leg).await;
        if let Err(e) = &found {
            tracing::warn!(leg = %key, "status look-up failed: {e:#}");
        }
        record(&app.pool, user, &key, run.as_ref(), &found, now).await?;
        if let (Ok(Some(status)), Some(cfg)) = (&found, &app.cfg.ntfy) {
            let to = Ntfy {
                http: &app.http,
                base: &cfg.url,
                token: &cfg.token,
            };
            // A failed message is not recorded as told: the next look-up says it.
            if let Err(e) = tell(&app.pool, &to, user, &key, &leg, status, now).await {
                tracing::warn!(leg = %key, "alert not sent: {e:#}");
            }
        }
        done += 1;
    }
    Ok(done)
}

/// Tells the owner what changed about a leg since they were last told, and
/// records what they now know. Nothing is recorded unless every message went.
async fn tell(
    pool: &MySqlPool,
    to: &Ntfy<'_>,
    user: &str,
    key: &str,
    leg: &Leg,
    status: &Status,
    now: DateTime<Utc>,
) -> Result<()> {
    let stored: Option<Option<String>> =
        sqlx::query_scalar("SELECT notified FROM leg_status WHERE user_id = ? AND leg_key = ?")
            .bind(user)
            .bind(key)
            .fetch_optional(pool)
            .await?;
    // Never told is the default; a stored value that does not read is a fault.
    let before: Told = match stored.flatten() {
        Some(j) => serde_json::from_str(&j).context("what the owner was last told")?,
        None => Told::default(),
    };
    let (alerts, told) = changes(leg, status, &before, now);
    for alert in &alerts {
        to.send(alert).await?;
    }
    if told != before {
        sqlx::query("UPDATE leg_status SET notified = ? WHERE user_id = ? AND leg_key = ?")
            .bind(serde_json::to_string(&told)?)
            .bind(user)
            .bind(key)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Every minute, for the Gmail owner.
pub async fn periodic(app: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
    loop {
        tick.tick().await;
        let Some(owner) = app.cfg.gmail.as_ref().map(|g| g.owner.clone()) else {
            continue;
        };
        if let Err(e) = once(&app, &owner, Utc::now()).await {
            tracing::warn!("status pass failed: {e:#}");
        }
        if let Err(e) = crate::leave::plan_due(&app, &owner, Utc::now()).await {
            tracing::warn!("leave planning failed: {e:#}");
        }
        if let Some(cfg) = &app.cfg.ntfy {
            let to = Ntfy {
                http: &app.http,
                base: &cfg.url,
                token: &cfg.token,
            };
            if let Err(e) = crate::leave::tell_due(&app, &to, &owner, Utc::now()).await {
                tracing::warn!("leave alert not sent: {e:#}");
            }
        }
    }
}
