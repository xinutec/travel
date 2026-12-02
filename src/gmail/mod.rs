//! Gmail, read-only: an access token from the refresh token, a search for
//! message ids, and one message as its raw RFC 822 bytes.

pub mod sync;

use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::config::GmailConfig;

#[derive(Debug, thiserror::Error)]
pub enum GmailError {
    /// Google refused the refresh token: revoked, or the client changed.
    /// Re-link with `scripts/google-auth.py`.
    #[error("Google refused the Gmail link ({0}); it needs linking again")]
    Revoked(String),
    #[error("Google answered HTTP {status}: {body}")]
    Http { status: u16, body: String },
    #[error("Google's answer could not be read: {0}")]
    Parse(String),
    #[error(transparent)]
    Network(#[from] reqwest::Error),
}

/// What a Gmail search lists: ids only.
#[derive(Debug, Deserialize)]
struct ListPage {
    #[serde(default)]
    messages: Vec<IdOnly>,
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IdOnly {
    id: String,
}

/// One message as Gmail's `format=raw` returns it.
#[derive(Debug, Deserialize)]
struct RawMessage {
    raw: String,
    #[serde(rename = "internalDate")]
    internal_date: String,
}

/// One message, ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub received_at: DateTime<Utc>,
    pub raw: Vec<u8>,
}

/// A short-lived access token, good for about an hour. A run asks for one at
/// the start and again if Gmail turns it away: waiting out the quota can make
/// a long backfill outlive it (`sync::run`).
pub async fn access_token(
    http: &reqwest::Client,
    token_url: &str,
    cfg: &GmailConfig,
) -> Result<String, GmailError> {
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
    }
    let res = http
        .post(token_url)
        .form(&[
            ("client_id", cfg.client_id.as_str()),
            ("client_secret", cfg.client_secret.as_str()),
            ("refresh_token", cfg.refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await?;
    let status = res.status().as_u16();
    let body = res.text().await?;
    if status == 400 || status == 401 {
        // `invalid_grant` is the revoked or expired refresh token.
        return Err(GmailError::Revoked(body));
    }
    if status != 200 {
        return Err(GmailError::Http { status, body });
    }
    serde_json::from_str::<Token>(&body)
        .map(|t| t.access_token)
        .map_err(|e| GmailError::Parse(e.to_string()))
}

async fn get(
    http: &reqwest::Client,
    url: String,
    token: &str,
    query: &[(&str, &str)],
) -> Result<String, GmailError> {
    let mut waited = 0;
    loop {
        let res = http
            .get(url.as_str())
            .bearer_auth(token)
            .query(query)
            .send()
            .await?;
        let status = res.status().as_u16();
        let retry_after = res
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let body = res.text().await?;
        if status == 200 {
            return Ok(body);
        }
        if is_rate_limited(status, &body) && waited < RATE_LIMIT_RETRIES {
            waited += 1;
            let pause = std::time::Duration::from_secs(retry_after.unwrap_or(60).clamp(1, 300));
            tracing::info!(
                status,
                attempt = waited,
                "Gmail rate limit; waiting {}s",
                pause.as_secs()
            );
            tokio::time::sleep(pause).await;
            continue;
        }
        return Err(GmailError::Http { status, body });
    }
}

/// How many times one request waits out a rate limit before the run gives up.
/// The per-user quota is per minute, so a minute's wait clears it.
const RATE_LIMIT_RETRIES: u32 = 10;

/// Gmail's "slow down": a 429, or a 403 whose reason is a rate or quota limit
/// (`rateLimitExceeded`, `userRateLimitExceeded`, `RATE_LIMIT_EXCEEDED`). Any
/// other 403 is a refusal and is not retried.
pub fn is_rate_limited(status: u16, body: &str) -> bool {
    status == 429
        || (status == 403
            && [
                "rateLimitExceeded",
                "userRateLimitExceeded",
                "RATE_LIMIT_EXCEEDED",
            ]
            .iter()
            .any(|r| body.contains(r)))
}

/// Every id the search finds, newest first, across all pages.
pub async fn search(
    http: &reqwest::Client,
    base: &str,
    token: &str,
    q: &str,
) -> Result<Vec<String>, GmailError> {
    let mut ids = Vec::new();
    let mut page_token: Option<String> = None;
    loop {
        let mut query = vec![("q", q), ("maxResults", "500")];
        if let Some(t) = page_token.as_deref() {
            query.push(("pageToken", t));
        }
        let body = get(http, format!("{base}messages"), token, &query).await?;
        let page: ListPage =
            serde_json::from_str(&body).map_err(|e| GmailError::Parse(e.to_string()))?;
        ids.extend(page.messages.into_iter().map(|m| m.id));
        match page.next_page_token {
            Some(t) => page_token = Some(t),
            None => return Ok(ids),
        }
    }
}

/// One message, raw.
pub async fn message(
    http: &reqwest::Client,
    base: &str,
    token: &str,
    id: &str,
) -> Result<Message, GmailError> {
    let body = get(
        http,
        format!("{base}messages/{id}"),
        token,
        &[("format", "raw")],
    )
    .await?;
    parse_raw(id, &body)
}

/// Gmail's `format=raw` answer: base64url bytes and the received time in
/// epoch milliseconds, as a string.
pub fn parse_raw(id: &str, body: &str) -> Result<Message, GmailError> {
    let m: RawMessage = serde_json::from_str(body).map_err(|e| GmailError::Parse(e.to_string()))?;
    // Gmail pads, and not always: read it either way.
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(m.raw.trim_end_matches('=').as_bytes())
        .map_err(|e| GmailError::Parse(format!("message {id}: {e}")))?;
    let millis: i64 = m.internal_date.parse().map_err(|_| {
        GmailError::Parse(format!("message {id}: internalDate {}", m.internal_date))
    })?;
    let received_at = DateTime::from_timestamp_millis(millis)
        .ok_or_else(|| GmailError::Parse(format!("message {id}: internalDate out of range")))?;
    Ok(Message {
        id: id.to_string(),
        received_at,
        raw,
    })
}

/// Who sent it and what it says it is, decoded, for the list of messages
/// nothing was found in.
pub fn sender_and_subject(raw: &[u8]) -> (String, String) {
    let Some(m) = mail_parser::MessageParser::default().parse(raw) else {
        return (String::new(), String::new());
    };
    let sender = m
        .from()
        .and_then(|f| f.first())
        .map(|a| match (a.name(), a.address()) {
            (Some(n), Some(e)) => format!("{n} <{e}>"),
            (None, Some(e)) => e.to_string(),
            (Some(n), None) => n.to_string(),
            (None, None) => String::new(),
        })
        .unwrap_or_default();
    (sender, m.subject().unwrap_or_default().to_string())
}
