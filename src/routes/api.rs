//! The signed-in API: who you are, the Gmail link and its reading, the
//! itinerary, and the mail nothing was found in.
//!
//! Everything is the Gmail owner's: another signed-in user sees an empty app.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use chrono::NaiveDateTime;
use serde::Serialize;
use ts_rs::TS;

use crate::error::AppError;
use crate::gmail::sync;
use crate::itinerary::{self, Leg};
use crate::session::AuthUser;
use crate::state::AppState;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Me {
    pub user_id: String,
    pub display_name: String,
    pub avatar_url: String,
}

/// GET /api/me
pub async fn me(State(app): State<AppState>, AuthUser(user): AuthUser) -> Json<Me> {
    Json(Me {
        avatar_url: format!("{}/avatar/{}/64", app.cfg.nc_base_url, user.user_id),
        user_id: user.user_id,
        display_name: user.display_name,
    })
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SyncState {
    pub done: u32,
    /// 0 until the search has said how many messages are new.
    pub total: u32,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct GmailStatus {
    /// This server reads Gmail for this user.
    pub linked: bool,
    #[ts(type = "string | null")]
    pub last_sync_at: Option<chrono::DateTime<chrono::Utc>>,
    pub last_error: Option<String>,
    pub messages: u32,
    pub syncing: Option<SyncState>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct AlertsStatus {
    /// This server tells this user when a train changes.
    pub sends: bool,
    /// The ntfy page to subscribe on, when the server knows it.
    pub subscribe: Option<String>,
}

/// GET /api/alerts: alerts go to the Gmail owner only.
pub async fn alerts_status(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Json<AlertsStatus> {
    let ntfy = app
        .cfg
        .ntfy
        .as_ref()
        .filter(|_| owner(&app, &user.user_id).is_some());
    Json(AlertsStatus {
        sends: ntfy.is_some(),
        subscribe: ntfy
            .and_then(|n| n.public_url.as_ref())
            .map(|u| format!("{u}/{}", crate::alerts::TOPIC)),
    })
}

/// The owner, or `None` for anyone else.
fn owner<'a>(app: &'a AppState, user_id: &str) -> Option<&'a crate::config::GmailConfig> {
    app.cfg.gmail.as_ref().filter(|g| g.owner == user_id)
}

fn count(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// GET /api/gmail
pub async fn gmail_status(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<GmailStatus>, AppError> {
    if owner(&app, &user.user_id).is_none() {
        return Ok(Json(GmailStatus {
            linked: false,
            last_sync_at: None,
            last_error: None,
            messages: 0,
            syncing: None,
        }));
    }
    let row: Option<(Option<NaiveDateTime>, Option<String>)> =
        sqlx::query_as("SELECT last_sync_at, last_error FROM gmail_account WHERE user_id = ?")
            .bind(&user.user_id)
            .fetch_optional(&app.pool)
            .await?;
    let (last_sync_at, last_error) = row.unwrap_or((None, None));
    let messages: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM source_message WHERE user_id = ?")
        .bind(&user.user_id)
        .fetch_one(&app.pool)
        .await?;
    Ok(Json(GmailStatus {
        linked: true,
        last_sync_at: last_sync_at.map(|t| t.and_utc()),
        last_error,
        messages: count(messages),
        syncing: app.sync_progress().map(|p| SyncState {
            done: p.done,
            total: p.total,
        }),
    }))
}

/// POST /api/gmail/sync → read new mail now. 409 while a run is going.
pub async fn sync_now(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<StatusCode, AppError> {
    if owner(&app, &user.user_id).is_none() {
        return Err(AppError::BadRequest(
            "This server reads no Gmail for you.".into(),
        ));
    }
    Ok(if sync::spawn(&app) {
        StatusCode::ACCEPTED
    } else {
        StatusCode::CONFLICT
    })
}

/// GET /api/itinerary → every leg, stay and event, merged and in order.
pub async fn itinerary(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Vec<Leg>>, AppError> {
    Ok(Json(
        crate::trips::itinerary(&app.pool, &user.user_id).await?,
    ))
}

/// GET /api/commute → the commute the loop last planned, either way, or
/// `null` (not its hours, not at its start, or no home or work set).
pub async fn commute(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Option<crate::commute::Commute>>, AppError> {
    Ok(Json(
        crate::commute::shown(&app.pool, &user.user_id, chrono::Utc::now()).await?,
    ))
}

/// What a stored extraction yields. It was checked to be a JSON array when
/// written, so one that no longer reads is a fault to report, not an empty trip.
fn stored_legs(json: &str, id: crate::ids::SourceMessageId) -> Result<Vec<Leg>, AppError> {
    itinerary::legs(json, id)
        .map_err(|e| AppError::Other(anyhow::anyhow!("stored extraction of message {id}: {e}")))
}

/// A stored message nothing was found in, or whose reading failed.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Unread {
    pub id: crate::ids::SourceMessageId,
    pub gmail_id: String,
    #[ts(type = "string")]
    pub received_at: chrono::DateTime<chrono::Utc>,
    pub sender: String,
    pub subject: String,
    /// Why reading it failed; `null` when it was read and held nothing.
    pub error: Option<String>,
}

/// GET /api/unread → newest first. A message is understood when it yields
/// something the itinerary shows; one that yields only other markup ("Review
/// your stay" is an `EmailMessage`) is as unread as one that yields `[]`.
pub async fn unread(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Vec<Unread>>, AppError> {
    type UnreadRow = (
        crate::ids::SourceMessageId,
        String,
        NaiveDateTime,
        String,
        String,
        Option<String>,
        Option<String>,
    );
    let rows: Vec<UnreadRow> = sqlx::query_as(
        "SELECT id, gmail_id, received_at, sender, subject, extracted, extract_error \
         FROM source_message WHERE user_id = ? ORDER BY received_at DESC",
    )
    .bind(&user.user_id)
    .fetch_all(&app.pool)
    .await?;
    // A message whose ticket came through a link it holds is understood too.
    let with_documents: Vec<crate::ids::SourceMessageId> = sqlx::query_scalar(
        "SELECT DISTINCT message_id FROM document WHERE user_id = ? \
         AND extracted IS NOT NULL AND extracted <> '[]'",
    )
    .bind(&user.user_id)
    .fetch_all(&app.pool)
    .await?;
    let mut out = Vec::new();
    for (id, gmail_id, received, sender, subject, extracted, error) in rows {
        if with_documents.contains(&id) {
            continue;
        }
        if let Some(json) = &extracted
            && !stored_legs(json, id)?.is_empty()
        {
            continue;
        }
        out.push(Unread {
            id,
            gmail_id,
            received_at: received.and_utc(),
            sender,
            subject,
            error,
        });
    }
    Ok(Json(out))
}
