//! `POST /internal/position`: health's OwnTracks proxy hands over each newest
//! fix. Only the newest is kept, for the Gmail owner: it says where the owner
//! would leave from for a train, nothing more.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use chrono::DateTime;
use serde::Deserialize;
use subtle::ConstantTimeEq;

use crate::error::AppError;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct PositionFix {
    /// Unix seconds, when the phone took it.
    pub at: i64,
    pub lat: f64,
    pub lon: f64,
    pub accuracy: Option<f64>,
}

/// The bearer token matches `POSITION_TOKEN`; unset, nobody is admitted.
fn admitted(app: &AppState, headers: &HeaderMap) -> bool {
    let Some(want) = app.cfg.position_token.as_deref() else {
        return false;
    };
    let got = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    got.as_bytes().ct_eq(want.as_bytes()).into()
}

pub async fn record(
    State(app): State<AppState>,
    headers: HeaderMap,
    Json(fix): Json<PositionFix>,
) -> Result<StatusCode, AppError> {
    if !admitted(&app, &headers) {
        return Ok(StatusCode::UNAUTHORIZED);
    }
    let Some(owner) = app.cfg.gmail.as_ref().map(|g| g.owner.clone()) else {
        return Ok(StatusCode::NO_CONTENT);
    };
    let valid = (-90.0..=90.0).contains(&fix.lat) && (-180.0..=180.0).contains(&fix.lon);
    let Some(at) = DateTime::from_timestamp(fix.at, 0).filter(|_| valid) else {
        return Ok(StatusCode::UNPROCESSABLE_ENTITY);
    };
    // A late, older fix (OwnTracks re-sends its queue) never replaces a newer one.
    sqlx::query(
        "INSERT INTO last_position (user_id, lat, lon, taken_at, accuracy) VALUES (?, ?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE \
           lat = IF(VALUES(taken_at) >= taken_at, VALUES(lat), lat), \
           lon = IF(VALUES(taken_at) >= taken_at, VALUES(lon), lon), \
           accuracy = IF(VALUES(taken_at) >= taken_at, VALUES(accuracy), accuracy), \
           taken_at = GREATEST(taken_at, VALUES(taken_at))",
    )
    .bind(&owner)
    .bind(fix.lat)
    .bind(fix.lon)
    .bind(at.naive_utc())
    .bind(fix.accuracy)
    .execute(&app.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
