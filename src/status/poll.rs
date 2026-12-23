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
use crate::history::{self, Entry};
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

struct Followed {
    run: Option<Run>,
    /// The boarding country's run, when the one followed is another's.
    board: Option<Run>,
    checked_at: DateTime<Utc>,
}

async fn row(pool: &MySqlPool, user: &str, key: &str) -> Result<Option<Followed>> {
    type Cols = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        NaiveDateTime,
    );
    let r: Option<Cols> = sqlx::query_as(
        "SELECT trip_id, stop_id, board_trip_id, board_stop_id, checked_at \
         FROM leg_status WHERE user_id = ? AND leg_key = ?",
    )
    .bind(user)
    .bind(key)
    .fetch_optional(pool)
    .await?;
    let run = |trip: Option<String>, stop: Option<String>| {
        trip.map(|trip_id| Run {
            trip_id,
            stop_id: stop.unwrap_or_default(),
        })
    };
    Ok(r.map(|(trip, stop, btrip, bstop, at)| Followed {
        run: run(trip, stop),
        board: run(btrip, bstop),
        checked_at: at.and_utc(),
    }))
}

/// Records a look-up. A failed one keeps the status already there.
async fn record(
    pool: &MySqlPool,
    user: &str,
    key: &str,
    run: Option<&Run>,
    board: Option<&Run>,
    found: &Result<Option<Status>>,
    now: DateTime<Utc>,
) -> Result<()> {
    let status = found.as_ref().ok().and_then(Option::as_ref);
    let error = found.as_ref().err().map(|e| format!("{e:#}"));
    let entry = Entry::Status {
        leg: key,
        run,
        board,
        status,
        error: error.as_deref(),
    };
    history::add(pool, user, now, &entry).await;
    sqlx::query(
        "INSERT INTO leg_status (user_id, leg_key, trip_id, stop_id, board_trip_id, \
         board_stop_id, status, checked_at, error) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON DUPLICATE KEY UPDATE \
         trip_id = VALUES(trip_id), stop_id = VALUES(stop_id), \
         board_trip_id = VALUES(board_trip_id), board_stop_id = VALUES(board_stop_id), \
         status = IF(VALUES(error) IS NULL, VALUES(status), status), \
         checked_at = VALUES(checked_at), error = VALUES(error)",
    )
    .bind(user)
    .bind(key)
    .bind(run.map(|r| r.trip_id.as_str()))
    .bind(run.map(|r| r.stop_id.as_str()))
    .bind(board.map(|r| r.trip_id.as_str()))
    .bind(board.map(|r| r.stop_id.as_str()))
    .bind(status.map(serde_json::to_string).transpose()?)
    .bind(now.naive_utc())
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

/// What one look-up found: the run, the boarding country's run, the status.
struct Found {
    run: Option<Run>,
    board: Option<Run>,
    status: Result<Option<Status>>,
}

/// Looks up one leg: the run first if it is not known yet, then its status.
/// Near the time, when the run is from another country's feed than the
/// boarding station's, the boarding country's run too, until one is found:
/// its departure is the measured one.
async fn look_up(
    client: &Transitous<'_>,
    known: Option<Run>,
    board: Option<Run>,
    leg: &Leg,
    now: DateTime<Utc>,
) -> Found {
    let run = match known {
        Some(r) => r,
        None => match client.find(leg).await {
            Ok(Some(r)) => r,
            Ok(None) => {
                return Found {
                    run: None,
                    board,
                    status: Ok(None),
                };
            }
            Err(e) => {
                return Found {
                    run: None,
                    board,
                    status: Err(e),
                };
            }
        },
    };
    let near = leg.starts.instant().is_some_and(|d| now >= d - NEAR);
    let board = match board {
        Some(b) => Some(b),
        None if near => match client.find_local(leg, &run).await {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!("boarding run not found: {e:#}");
                None
            }
        },
        None => None,
    };
    let main = client.follow(&run, leg).await;
    let status = match (main, &board) {
        (Ok(Some(m)), Some(b)) => match client.follow(b, leg).await {
            Ok(local) => Ok(Some(super::transitous::combine(m, local))),
            // The boarding run failing leaves the main run's reading.
            Err(e) => {
                tracing::warn!("boarding run look-up failed: {e:#}");
                Ok(Some(m))
            }
        },
        (other, _) => other,
    };
    Found {
        run: Some(run),
        board,
        status,
    }
}

/// One pass over the owner's trains; returns how many were looked up.
pub async fn once(app: &AppState, user: &str, now: DateTime<Utc>) -> Result<usize> {
    let legs = crate::trips::itinerary(&app.pool, user).await?;
    once_with(app, user, now, &legs).await
}

/// [`once`] over an itinerary already built: the minute loop builds
/// one per tick for all its steps.
pub async fn once_with(
    app: &AppState,
    user: &str,
    now: DateTime<Utc>,
    legs: &[crate::itinerary::Leg],
) -> Result<usize> {
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let mut done = 0;
    for leg in legs {
        let Some(key) = leg.key() else { continue };
        let prev = row(&app.pool, user, &key).await?;
        if !due(leg, prev.as_ref().map(|r| r.checked_at), now) {
            continue;
        }
        // A station the ticket did not place is placed once, for the card.
        if let Some(from) = leg.from.as_ref().filter(|p| p.geo.is_none()) {
            match client.boarding(from).await {
                Ok(Some(at)) => crate::station_geo::remember(&app.pool, from, at).await?,
                Ok(None) => {}
                Err(e) => tracing::warn!(leg = %key, "station not placed: {e:#}"),
            }
        }
        let (known, board) = prev.map_or((None, None), |r| (r.run, r.board));
        let Found {
            run,
            board,
            status: found,
        } = look_up(&client, known, board, leg, now).await;
        if let Err(e) = &found {
            tracing::warn!(leg = %key, "status look-up failed: {e:#}");
        }
        record(
            &app.pool,
            user,
            &key,
            run.as_ref(),
            board.as_ref(),
            &found,
            now,
        )
        .await?;
        if let (Ok(Some(status)), Some(cfg)) = (&found, &app.cfg.ntfy) {
            let to = Ntfy {
                http: &app.http,
                base: &cfg.url,
                token: &cfg.token,
            };
            // A failed message is not recorded as told: the next look-up says it.
            if let Err(e) = tell(&app.pool, &to, user, &key, leg, status, now).await {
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
        history::add(pool, user, now, &Entry::Alert { leg: key, alert }).await;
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
        // One itinerary for the whole tick: every step reads the same legs,
        // and the mail is read and merged once a minute, not once a step.
        // What a step writes (a status, a plan) the others see next tick.
        let legs = match crate::trips::itinerary(&app.pool, &owner).await {
            Ok(legs) => legs,
            Err(e) => {
                tracing::warn!("itinerary not built: {e:#}");
                continue;
            }
        };
        // Where the owner is, first: every step below reads it.
        if let Some(cfg) = &app.cfg.health {
            let health = crate::health::Health {
                http: &app.http,
                cfg,
            };
            if let Err(e) = crate::health::pull_position(&app.pool, &health, &owner).await {
                tracing::warn!("position not read from health: {e:#}");
            }
        }
        let now = Utc::now();
        if let Err(e) = crate::prune::old(&app.pool, now).await {
            tracing::warn!("old rows not pruned: {e:#}");
        }
        if let Err(e) = once_with(&app, &owner, now, &legs).await {
            tracing::warn!("status pass failed: {e:#}");
        }
        if let Err(e) = crate::leave::plan_due_with(&app, &owner, now, &legs).await {
            tracing::warn!("leave planning failed: {e:#}");
        }
        if let Err(e) = crate::walks::ensure_with(&app, &legs).await {
            tracing::warn!("walk planning failed: {e:#}");
        }
        if let Err(e) = crate::homeward::plan_due_with(&app, &owner, now, &legs).await {
            tracing::warn!("planning the way home failed: {e:#}");
        }
        if let Err(e) = crate::commute::plan_due_with(&app, &owner, now).await {
            tracing::warn!("planning the commute failed: {e:#}");
        }
        if let Some(cfg) = &app.cfg.ntfy {
            let to = Ntfy {
                http: &app.http,
                base: &cfg.url,
                token: &cfg.token,
            };
            if let Err(e) = crate::leave::tell_due_with(&app, &to, &owner, now, &legs).await {
                tracing::warn!("leave alert not sent: {e:#}");
            }
        }
    }
}
