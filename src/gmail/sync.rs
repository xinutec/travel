//! Bringing the owner's booking mail home: search Gmail, store each new
//! message verbatim, and run the extractor over it.
//!
//! ⚠ **`synced_through` moves only when a run COMPLETES.** A run that dies half
//! way searches the same window again next time; a message already stored is
//! skipped by its Gmail id, so an interrupted run costs time and never a gap.
//! Each search reaches a day behind the mark, because Gmail's `after:` is
//! coarse and a message can be indexed after its received time.

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use sqlx::MySqlPool;

use super::{GmailError, access_token, message, search, sender_and_subject};
use crate::config::GmailConfig;
use crate::state::AppState;
use crate::{booking, eurostar, extract, sncf, swiss, trainline};

/// Between messages, so a first run's hundreds of fetches stay polite. Gmail
/// also meters a per-user quota a minute; hitting it waits (`super::get`).
const BETWEEN_MESSAGES: std::time::Duration = std::time::Duration::from_millis(250);

/// How often the owner's mail is read.
const EVERY: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// What one completed run did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub found: usize,
    pub stored: usize,
    pub extracted: usize,
}

/// How far a completed run has read, and with which search.
async fn mark(pool: &MySqlPool, user_id: &str) -> Result<(Option<DateTime<Utc>>, Option<String>)> {
    let row: Option<(Option<chrono::NaiveDateTime>, Option<String>)> = sqlx::query_as(
        "SELECT synced_through, searched_query FROM gmail_account WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map_or((None, None), |(t, q)| (t.map(|t| t.and_utc()), q)))
}

/// The search for this run: the configured one, from a day behind the mark,
/// or `backfill_days` back on the first run.
pub fn query(cfg: &GmailConfig, through: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let from = match through {
        Some(t) => t - Duration::days(1),
        None => now - Duration::days(i64::from(cfg.backfill_days)),
    };
    format!("({}) after:{}", cfg.query, from.timestamp())
}

async fn known(pool: &MySqlPool, user_id: &str, gmail_id: &str) -> Result<bool> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM source_message WHERE user_id = ? AND gmail_id = ?",
    )
    .bind(user_id)
    .bind(gmail_id)
    .fetch_one(pool)
    .await?;
    Ok(n > 0)
}

/// Stores a message verbatim; its row id.
pub async fn store(
    pool: &MySqlPool,
    user_id: &str,
    m: &super::Message,
) -> Result<crate::ids::SourceMessageId> {
    let (sender, subject) = sender_and_subject(&m.raw);
    let r = sqlx::query(
        "INSERT INTO source_message (user_id, gmail_id, received_at, sender, subject, raw) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(&m.id)
    .bind(m.received_at.naive_utc())
    .bind(sender.chars().take(1024).collect::<String>())
    .bind(subject.chars().take(2048).collect::<String>())
    .bind(&m.raw)
    .execute(pool)
    .await?;
    Ok(crate::ids::SourceMessageId(r.last_insert_id()))
}

/// Runs the extractor over one stored message and records the answer, or why
/// there is none.
pub async fn extract_one(
    pool: &MySqlPool,
    binary: &str,
    version: &str,
    id: crate::ids::SourceMessageId,
) -> Result<bool> {
    let (raw, received, sender, subject): (Vec<u8>, chrono::NaiveDateTime, String, String) =
        sqlx::query_as("SELECT raw, received_at, sender, subject FROM source_message WHERE id = ?")
            .bind(id)
            .fetch_one(pool)
            .await?;
    let (extracted, error) = match extract::extract(binary, &raw, received.and_utc()).await {
        Ok(json) if json == "[]" && eurostar::applies(&sender, &subject) => {
            (Some(read_eurostar(&subject, &raw).unwrap_or(json)), None)
        }
        Ok(json) if json == "[]" && booking::applies(&sender, &subject) => {
            (Some(read_booking(&subject, &raw).unwrap_or(json)), None)
        }
        Ok(json) if json == "[]" && sncf::applies(&sender, &subject) => {
            (Some(read_sncf(&subject, &raw).unwrap_or(json)), None)
        }
        Ok(json) if json == "[]" && trainline::applies(&sender, &subject) => {
            (Some(read_trainline(&raw).unwrap_or(json)), None)
        }
        Ok(json) if json == "[]" && swiss::applies(&sender, &subject) => {
            (Some(read_swiss(&subject, &raw).unwrap_or(json)), None)
        }
        Ok(json) => (Some(json), None),
        Err(e) => (None, Some(format!("{e:#}"))),
    };
    let ok = extracted.is_some();
    sqlx::query(
        "UPDATE source_message SET extracted = ?, extract_error = ?, extractor_version = ?, \
         extracted_at = ? WHERE id = ?",
    )
    .bind(extracted)
    .bind(error)
    .bind(version)
    .bind(Utc::now().naive_utc())
    .bind(id)
    .execute(pool)
    .await?;
    Ok(ok)
}

/// A message from Eurostar, read by [`eurostar::read_message`] from its HTML.
fn read_eurostar(subject: &str, raw: &[u8]) -> Option<String> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    let found = eurostar::read_message(subject, &msg.body_html(0)?)?;
    serde_json::to_string(&found).ok()
}

/// A stay confirmed by Booking.com, read by [`booking::read`].
fn read_booking(subject: &str, raw: &[u8]) -> Option<String> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    let found = booking::read(subject, &msg.body_html(0)?)?;
    serde_json::to_string(&[found]).ok()
}

/// A booking email from SNCF Connect, read by [`sncf::read_message`].
fn read_sncf(subject: &str, raw: &[u8]) -> Option<String> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    let found = sncf::read_message(subject, &msg.body_html(0)?)?;
    serde_json::to_string(&found).ok()
}

/// A delay email from Trainline, read by [`trainline::read_delay`].
fn read_trainline(raw: &[u8]) -> Option<String> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    let found = trainline::read_delay(&msg.body_html(0)?)?;
    serde_json::to_string(&[found]).ok()
}

/// Flights booked with SWISS, or one's delay, read by [`swiss::read_message`].
fn read_swiss(subject: &str, raw: &[u8]) -> Option<String> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    let found = swiss::read_message(subject, &msg.body_html(0)?, &swiss::calendars(&msg))?;
    serde_json::to_string(&found).ok()
}

/// What reads the mail, as stored beside each result: kitinerary and this
/// app's own readers. A change to either reads every message again.
pub async fn readers(binary: &str) -> Result<String> {
    Ok(format!(
        "{} + {} + {} + {} + {} + {}",
        extract::version(binary).await?,
        eurostar::VERSION,
        trainline::VERSION,
        sncf::VERSION,
        booking::VERSION,
        swiss::VERSION
    ))
}

/// Every message of this user the current extractor has not read: new ones,
/// all of them after an upgrade, and any whose reading failed — a timeout or a
/// killed process is no verdict on the message, so it is tried again.
pub async fn stale(
    pool: &MySqlPool,
    user_id: &str,
    version: &str,
) -> Result<Vec<crate::ids::SourceMessageId>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM source_message WHERE user_id = ? \
         AND (extracted IS NULL OR extractor_version IS NULL OR extractor_version <> ?) \
         ORDER BY received_at",
    )
    .bind(user_id)
    .bind(version)
    .fetch_all(pool)
    .await?)
}

/// One run for the owner. `progress` hears `(done, total)` per message.
// dev-lint: allow-sqlx each message commits alone on purpose: what was fetched is kept when a later fetch fails, and the mark moves only after the last one
pub async fn run(
    app: &AppState,
    cfg: &GmailConfig,
    mut progress: impl FnMut(u32, u32),
) -> Result<Outcome> {
    let pool = &app.pool;
    let user = cfg.owner.as_str();
    let now = Utc::now();
    let version = readers(&app.cfg.extractor).await?;
    let mut token = access_token(&app.http, &app.cfg.google_token_url, cfg).await?;
    // A mark made with another search says nothing about this one: a sender
    // added is read back over the whole window. Stored messages are skipped.
    let (marked, searched) = mark(pool, user).await?;
    // No search recorded (a mark from before this was kept) is not known to
    // be this one either.
    let through = match searched {
        Some(q) if q == cfg.query => marked,
        _ => None,
    };
    let ids = search(
        &app.http,
        &app.cfg.gmail_base_url,
        &token,
        &query(cfg, through, now),
    )
    .await
    .context("searching Gmail")?;
    let mut outcome = Outcome {
        found: ids.len(),
        ..Outcome::default()
    };
    // The mark only moves forward: a search read again from the start moves
    // it no further back than it was.
    let mut newest = marked;
    // Oldest first, so a run cut short has moved forward in order.
    let fresh: Vec<&String> = {
        let mut v = Vec::new();
        for id in ids.iter().rev() {
            if !known(pool, user, id).await? {
                v.push(id);
            }
        }
        v
    };
    let total = u32::try_from(fresh.len()).unwrap_or(u32::MAX);
    for (n, id) in fresh.into_iter().enumerate() {
        let m = match message(&app.http, &app.cfg.gmail_base_url, &token, id).await {
            // The token expired mid-run: one fresh token, one more try.
            Err(GmailError::Http { status: 401, .. }) => {
                token = access_token(&app.http, &app.cfg.google_token_url, cfg).await?;
                message(&app.http, &app.cfg.gmail_base_url, &token, id).await
            }
            other => other,
        }
        .with_context(|| format!("fetching message {id}"))?;
        let row = store(pool, user, &m).await?;
        outcome.stored += 1;
        // Read now, so a run cut short leaves what it fetched already read.
        if extract_one(pool, &app.cfg.extractor, &version, row).await? {
            outcome.extracted += 1;
        }
        newest = newest.max(Some(m.received_at));
        progress(u32::try_from(n + 1).unwrap_or(u32::MAX), total);
        tokio::time::sleep(BETWEEN_MESSAGES).await;
    }
    // What an older extractor read, or an earlier run stored and never read.
    for id in stale(pool, user, &version).await? {
        if extract_one(pool, &app.cfg.extractor, &version, id).await? {
            outcome.extracted += 1;
        }
    }
    // Tickets behind links in the mail (Eurostar's Wallet passes). A failure
    // here is the document's, recorded on it; the mail run stands.
    if let Err(e) = crate::documents::sweep(app, &version, user).await {
        tracing::warn!("ticket documents: {e:#}");
    }
    sqlx::query(
        "INSERT INTO gmail_account (user_id, synced_through, last_sync_at, last_error, \
         searched_query) VALUES (?, ?, ?, NULL, ?) ON DUPLICATE KEY UPDATE \
         synced_through = VALUES(synced_through), last_sync_at = VALUES(last_sync_at), \
         last_error = NULL, searched_query = VALUES(searched_query)",
    )
    .bind(user)
    .bind(newest.unwrap_or(now).naive_utc())
    .bind(now.naive_utc())
    .bind(&cfg.query)
    .execute(pool)
    .await?;
    Ok(outcome)
}

/// [`run`] through the app: progress for the settings page, and a failure
/// recorded on the account rather than only in the log.
pub async fn run_for(app: &AppState) -> Result<Outcome> {
    let cfg = app.cfg.gmail.clone().context("Gmail is not linked")?;
    let tracker = app.clone();
    let result = run(app, &cfg, move |done, total| {
        tracker.set_sync_progress(done, total)
    })
    .await;
    if let Err(e) = &result {
        sqlx::query(
            "INSERT INTO gmail_account (user_id, last_sync_at, last_error) VALUES (?, ?, ?) \
             ON DUPLICATE KEY UPDATE last_sync_at = VALUES(last_sync_at), \
             last_error = VALUES(last_error)",
        )
        .bind(&cfg.owner)
        .bind(Utc::now().naive_utc())
        .bind(format!("{e:#}"))
        .execute(&app.pool)
        .await?;
    }
    result
}

fn log(result: Result<Outcome>) {
    match result {
        Ok(o) => tracing::info!(
            found = o.found,
            stored = o.stored,
            extracted = o.extracted,
            "Gmail sync done"
        ),
        Err(e) => tracing::warn!("Gmail sync failed: {e:#}"),
    }
}

/// Starts a run in the background unless one is going; `false` if it was.
pub fn spawn(app: &AppState) -> bool {
    let Some(guard) = app.begin_sync() else {
        return false;
    };
    let app = app.clone();
    tokio::spawn(async move {
        let _guard = guard;
        log(run_for(&app).await);
    });
    true
}

/// Every [`EVERY`], starting at boot.
pub async fn periodic(app: AppState) {
    let mut tick = tokio::time::interval(EVERY);
    loop {
        tick.tick().await;
        if app.cfg.gmail.is_none() {
            continue;
        }
        let Some(guard) = app.begin_sync() else {
            continue;
        };
        log(run_for(&app).await);
        drop(guard);
    }
}
