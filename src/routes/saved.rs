//! The owner's own places, as they set them in Settings (`saved.rs`): read,
//! set, cleared, pinned where the phone is, and looked up by address. The
//! owner's only: another user has none.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::error::AppError;
use crate::saved::{self, Role, SavedPlace};
use crate::session::AuthUser;
use crate::state::AppState;
use crate::status::transitous::Transitous;

fn owner(app: &AppState, user: &str) -> Result<(), AppError> {
    match app.cfg.gmail.as_ref() {
        Some(g) if g.owner == user => Ok(()),
        _ => Err(AppError::BadRequest(
            "This server keeps no places for you.".into(),
        )),
    }
}

fn transitous(app: &AppState) -> Transitous<'_> {
    Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    }
}

/// GET /api/saved/{role}
pub async fn get(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Path(role): Path<Role>,
) -> Result<Json<Option<SavedPlace>>, AppError> {
    if owner(&app, &user.user_id).is_err() {
        return Ok(Json(None));
    }
    Ok(Json(saved::get(&app.pool, &user.user_id, role).await?))
}

/// PUT /api/saved/{role}
pub async fn set(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Path(role): Path<Role>,
    Json(p): Json<SavedPlace>,
) -> Result<StatusCode, AppError> {
    owner(&app, &user.user_id)?;
    let valid = (-90.0..=90.0).contains(&p.lat)
        && (-180.0..=180.0).contains(&p.lon)
        && !p.label.trim().is_empty()
        && p.label.len() <= 255;
    if !valid {
        return Err(AppError::BadRequest("That is not a place.".into()));
    }
    saved::set(&app.pool, &user.user_id, role, &p).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /api/saved/{role}
pub async fn clear(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Path(role): Path<Role>,
) -> Result<StatusCode, AppError> {
    owner(&app, &user.user_id)?;
    saved::clear(&app.pool, &user.user_id, role).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct Search {
    q: String,
}

/// GET /api/places?q=… → places to pick from.
pub async fn search(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Query(s): Query<Search>,
) -> Result<Json<Vec<SavedPlace>>, AppError> {
    owner(&app, &user.user_id)?;
    let q = s.q.trim();
    if q.len() < 3 {
        return Ok(Json(Vec::new()));
    }
    // Places near where the owner last was come first.
    let near = crate::leave::position(&app.pool, &user.user_id)
        .await?
        .map(|p| p.at);
    Ok(Json(saved::search(&transitous(&app), q, near).await?))
}

/// PUT /api/pin/{role} → the place is where the owner's phone is now
/// (OwnTracks).
pub async fn pin(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Path(role): Path<Role>,
) -> Result<Json<SavedPlace>, AppError> {
    owner(&app, &user.user_id)?;
    let pos = crate::leave::position(&app.pool, &user.user_id).await?;
    let fresh = pos.filter(|p| chrono::Utc::now() - p.taken <= chrono::Duration::minutes(30));
    let Some(p) = fresh else {
        return Err(AppError::BadRequest(
            "Your phone has not said where it is in the last half hour.".into(),
        ));
    };
    let kept = saved::get(&app.pool, &user.user_id, role)
        .await?
        .map(|h| h.label);
    let place = saved::pinned(&transitous(&app), role, p.at, kept).await?;
    saved::set(&app.pool, &user.user_id, role, &place).await?;
    Ok(Json(place))
}
