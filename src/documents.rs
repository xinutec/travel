//! Ticket documents behind a stored message's links (docs/design/tickets.md):
//! Eurostar's ticket email carries no ticket, only a link to its Wallet pass.
//! The pass is fetched once, kept verbatim, and read by kitinerary like a
//! message; the itinerary takes what it yields beside the mail's.
//!
//! ⚠ **One request per link, ever**, unless it failed, and then at most daily:
//! it is someone else's server, and the link is in the owner's own mail.

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::MySqlPool;

use crate::state::AppState;
use crate::{eurostar, extract};

/// Names the software only.
const USER_AGENT: &str = "travel-itinerary/0.1 (self-hosted)";
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// A failed fetch is tried again after this.
const RETRY: Duration = Duration::days(1);

fn hash(link: &str) -> String {
    hex::encode(Sha256::digest(link.as_bytes()))
}

/// The links worth following in a stored message: today, Eurostar's ticket
/// email's Wallet passes.
pub fn links(sender: &str, subject: &str, raw: &[u8]) -> Vec<String> {
    if !eurostar::is_tickets(sender, subject) {
        return Vec::new();
    }
    mail_parser::MessageParser::default()
        .parse(raw)
        .and_then(|m| m.body_html(0).map(|h| eurostar::ticket_links(&h)))
        .unwrap_or_default()
}

/// Fetches each link not held yet (or failed more than [`RETRY`] ago) and
/// reads it. Returns how many were fetched.
pub async fn fetch(
    app: &AppState,
    version: &str,
    user: &str,
    message_id: crate::ids::SourceMessageId,
    links: &[String],
    now: DateTime<Utc>,
) -> Result<usize> {
    let pool = &app.pool;
    let mut fetched = 0;
    for link in links {
        let key = hash(link);
        let held: Option<(Option<String>, chrono::NaiveDateTime)> = sqlx::query_as(
            "SELECT fetch_error, fetched_at FROM document WHERE user_id = ? AND link_hash = ?",
        )
        .bind(user)
        .bind(&key)
        .fetch_optional(pool)
        .await?;
        if let Some((error, at)) = held
            && (error.is_none() || now - at.and_utc() < RETRY)
        {
            continue;
        }
        let got = get(&app.http, link).await;
        let (content_type, bytes, error) = match got {
            Ok((t, b)) => (t, Some(b), None),
            Err(e) => (None, None, Some(format!("{e:#}"))),
        };
        sqlx::query(
            "INSERT INTO document (user_id, message_id, link, link_hash, content_type, bytes, \
             fetched_at, fetch_error) VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON DUPLICATE KEY UPDATE \
             content_type = VALUES(content_type), bytes = VALUES(bytes), \
             fetched_at = VALUES(fetched_at), fetch_error = VALUES(fetch_error), \
             extracted = NULL, extractor_version = NULL",
        )
        .bind(user)
        .bind(message_id)
        .bind(link)
        .bind(&key)
        .bind(content_type)
        .bind(bytes)
        .bind(now.naive_utc())
        .bind(error)
        .execute(pool)
        .await?;
        fetched += 1;
    }
    read_stale(pool, &app.cfg.extractor, version, user).await?;
    Ok(fetched)
}

async fn get(http: &reqwest::Client, link: &str) -> Result<(Option<String>, Vec<u8>)> {
    let resp = http
        .get(link)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .timeout(TIMEOUT)
        .send()
        .await
        .context("fetching a ticket document")?
        .error_for_status()
        .context("fetching a ticket document")?;
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    Ok((content_type, resp.bytes().await?.to_vec()))
}

/// Reads every held document the current extractor has not.
pub async fn read_stale(
    pool: &MySqlPool,
    extractor: &str,
    version: &str,
    user: &str,
) -> Result<()> {
    let ids: Vec<(u64, Vec<u8>, chrono::NaiveDateTime)> = sqlx::query_as(
        "SELECT id, bytes, fetched_at FROM document WHERE user_id = ? AND bytes IS NOT NULL \
         AND (extractor_version IS NULL OR extractor_version <> ?)",
    )
    .bind(user)
    .bind(version)
    .fetch_all(pool)
    .await?;
    for (id, bytes, at) in ids {
        let (extracted, error) = match extract::extract(extractor, &bytes, at.and_utc()).await {
            Ok(json) => (Some(json), None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        sqlx::query(
            "UPDATE document SET extracted = ?, extract_error = ?, extractor_version = ?, \
             extracted_at = ? WHERE id = ?",
        )
        .bind(extracted)
        .bind(error)
        .bind(version)
        .bind(Utc::now().naive_utc())
        .bind(id)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Follows the links in the owner's stored messages that have any (Eurostar's
/// ticket emails), then reads what is held. Returns how many were fetched.
pub async fn sweep(app: &AppState, version: &str, user: &str) -> Result<usize> {
    let rows: Vec<(crate::ids::SourceMessageId, String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT id, sender, subject, raw FROM source_message WHERE user_id = ? \
         AND subject LIKE 'Your Eurostar tickets%'",
    )
    .bind(user)
    .fetch_all(&app.pool)
    .await?;
    let mut fetched = 0;
    for (id, sender, subject, raw) in rows {
        let found = links(&sender, &subject, &raw);
        fetched += fetch(app, version, user, id, &found, Utc::now()).await?;
    }
    read_stale(&app.pool, &app.cfg.extractor, version, user).await?;
    Ok(fetched)
}
