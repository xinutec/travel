//! Health's OwnTracks proxy hands over the owner's newest fix: admitted by
//! its token only, kept for the owner, and never replaced by an older one.
//! Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::NaiveDateTime;
use tower::ServiceExt;
use travel::config::Config;
use travel::routes;
use travel::state::AppState;

const OWNER: &str = "position-owner";

fn app(pool: sqlx::MySqlPool, token: Option<&str>) -> axum::Router {
    let cfg = Config {
        gmail: Some(gmail_link::gmail(OWNER)),
        position_token: token.map(String::from),
        ..app_config::config()
    };
    routes::router(AppState::new(pool, cfg, reqwest::Client::new()))
}

async fn post(app: &axum::Router, auth: Option<&str>, body: &str) -> StatusCode {
    let mut req = Request::post("/internal/position").header("content-type", "application/json");
    if let Some(a) = auth {
        req = req.header("authorization", a);
    }
    app.clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
        .status()
}

async fn kept(pool: &sqlx::MySqlPool) -> Option<(f64, f64, NaiveDateTime)> {
    sqlx::query_as("SELECT lat, lon, taken_at FROM last_position WHERE user_id = ?")
        .bind(OWNER)
        .fetch_optional(pool)
        .await
        .unwrap()
}

const NEWER: &str = r#"{"at": 1900000060, "lat": 49.01, "lon": 8.41, "accuracy": 8}"#;
const OLDER: &str = r#"{"at": 1900000000, "lat": 49.0, "lon": 8.4, "accuracy": 12}"#;

#[tokio::test]
async fn the_newest_fix_is_kept_and_only_the_token_is_admitted() {
    let (pool, _guard) = common::setup(OWNER).await;
    let app = app(pool.clone(), Some("pos-secret"));

    assert_eq!(post(&app, None, NEWER).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        post(&app, Some("Bearer wrong"), NEWER).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(kept(&pool).await, None);

    assert_eq!(
        post(&app, Some("Bearer pos-secret"), NEWER).await,
        StatusCode::NO_CONTENT
    );
    // OwnTracks re-sends its queue: an older fix arriving later changes nothing.
    assert_eq!(
        post(&app, Some("Bearer pos-secret"), OLDER).await,
        StatusCode::NO_CONTENT
    );
    let (lat, lon, at) = kept(&pool).await.expect("kept");
    assert_eq!((lat, lon), (49.01, 8.41));
    assert_eq!(at.and_utc().timestamp(), 1900000060);

    let nonsense = r#"{"at": 1900000100, "lat": 123.0, "lon": 8.4}"#;
    assert_eq!(
        post(&app, Some("Bearer pos-secret"), nonsense).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn without_a_configured_token_nobody_is_admitted() {
    let (pool, _guard) = common::setup(OWNER).await;
    let app = app(pool.clone(), None);
    assert_eq!(
        post(&app, Some("Bearer "), NEWER).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(kept(&pool).await, None);
}
