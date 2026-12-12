//! Ticket PDFs as the mail carried them, for an inspector who wants paper: the
//! PDF attachments of a stored message, listed and served as they are. Only
//! the owner's messages; nothing is converted or kept apart.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use mail_parser::MessageParser;
use serde::Serialize;
use ts_rs::TS;

use crate::error::AppError;
use crate::session::AuthUser;
use crate::state::AppState;

/// One PDF attached to a message.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Pdf {
    /// Its place among the message's PDFs, for `/api/messages/{id}/pdfs/{index}`.
    pub index: u32,
    pub name: Option<String>,
    pub bytes: u32,
}

async fn raw(
    app: &AppState,
    user: &str,
    id: crate::ids::SourceMessageId,
) -> Result<Vec<u8>, AppError> {
    sqlx::query_scalar("SELECT raw FROM source_message WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user)
        .fetch_optional(&app.pool)
        .await?
        .ok_or(AppError::NotFound)
}

/// The message's PDF attachments: name and bytes, in order.
pub fn attached(raw: &[u8]) -> Vec<(Option<String>, Vec<u8>)> {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return Vec::new();
    };
    msg.attachments()
        .filter(|p| {
            let typed = p.is_content_type("application", "pdf");
            let named = p
                .attachment_name()
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".pdf"));
            typed || named
        })
        .map(|p| {
            (
                p.attachment_name().map(str::to_string),
                p.decoded().into_owned(),
            )
        })
        .collect()
}

/// GET /api/messages/{id}/pdfs
pub async fn list(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<crate::ids::SourceMessageId>,
) -> Result<Json<Vec<Pdf>>, AppError> {
    let raw = raw(&app, &user.user_id, id).await?;
    Ok(Json(
        attached(&raw)
            .into_iter()
            .enumerate()
            .map(|(i, (name, bytes))| Pdf {
                index: u32::try_from(i).unwrap_or(u32::MAX),
                name,
                bytes: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
            })
            .collect(),
    ))
}

/// GET /api/messages/{id}/pdfs/{index} → the PDF, shown in the browser.
pub async fn one(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Path((id, index)): Path<(crate::ids::SourceMessageId, usize)>,
) -> Result<Response, AppError> {
    let raw = raw(&app, &user.user_id, id).await?;
    let (name, bytes) = attached(&raw)
        .into_iter()
        .nth(index)
        .ok_or(AppError::NotFound)?;
    let name = name.unwrap_or_else(|| "ticket.pdf".into()).replace('"', "");
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf".to_string()),
            // A stored message never changes, so neither does its PDF; private,
            // as it is the owner's alone.
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("inline; filename=\"{name}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}
