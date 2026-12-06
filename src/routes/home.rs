//! Home, as the owner sets it in Settings (`home.rs`): read, set, cleared, and
//! looked up by address. The owner's only: another user has none.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::error::AppError;
use crate::home::{self, Home};
use crate::session::AuthUser;
use crate::state::AppState;
use crate::status::transitous::Transitous;

fn owner(app: &AppState, user: &str) -> Result<(), AppError> {
    match app.cfg.gmail.as_ref() {
        Some(g) if g.owner == user => Ok(()),
        _ => Err(AppError::BadRequest(
            "This server keeps no home for you.".into(),
        )),
    }
}

/// GET /api/home
pub async fn get(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Option<Home>>, AppError> {
    if owner(&app, &user.user_id).is_err() {
        return Ok(Json(None));
    }
    Ok(Json(home::get(&app.pool, &user.user_id).await?))
}

/// PUT /api/home
pub async fn set(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Json(h): Json<Home>,
) -> Result<StatusCode, AppError> {
    owner(&app, &user.user_id)?;
    let valid = (-90.0..=90.0).contains(&h.lat)
        && (-180.0..=180.0).contains(&h.lon)
        && !h.label.trim().is_empty()
        && h.label.len() <= 255;
    if !valid {
        return Err(AppError::BadRequest("That is not a place.".into()));
    }
    home::set(&app.pool, &user.user_id, &h).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /api/home
pub async fn clear(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<StatusCode, AppError> {
    owner(&app, &user.user_id)?;
    home::clear(&app.pool, &user.user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct Search {
    q: String,
}

/// GET /api/places?q=… → places to pick a home from.
pub async fn search(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
    Query(s): Query<Search>,
) -> Result<Json<Vec<Home>>, AppError> {
    owner(&app, &user.user_id)?;
    let q = s.q.trim();
    if q.len() < 3 {
        return Ok(Json(Vec::new()));
    }
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    // Places near where the owner last was come first.
    let near = crate::leave::position(&app.pool, &user.user_id)
        .await?
        .map(|p| p.at);
    Ok(Json(home::search(&client, q, near).await?))
}

/// PUT /api/pin-home → home is where the owner's phone is now (OwnTracks).
pub async fn here(
    State(app): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Home>, AppError> {
    owner(&app, &user.user_id)?;
    let pos = crate::leave::position(&app.pool, &user.user_id).await?;
    let fresh = pos.filter(|p| chrono::Utc::now() - p.taken <= chrono::Duration::minutes(30));
    let Some(p) = fresh else {
        return Err(AppError::BadRequest(
            "Your phone has not said where it is in the last half hour.".into(),
        ));
    };
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let kept = home::get(&app.pool, &user.user_id).await?.map(|h| h.label);
    let h = home::pinned(&client, p.at, kept).await?;
    home::set(&app.pool, &user.user_id, &h).await?;
    Ok(Json(h))
}
