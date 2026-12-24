//! The owner's position is read from health each minute: with travel's token,
//! kept newest-first, and nothing kept when health has none. Needs the gate's
//! MariaDB.

mod common;

use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use health_api::v1::{POSITION, Position, TOKEN_HEADER};
use travel::config::HealthConfig;
use travel::health::{Health, pull_position};

const OWNER: &str = "pull-owner";

/// What the stand-in health answers next.
type Next = Arc<Mutex<Option<Position>>>;

async fn position(
    State(next): State<Next>,
    h: HeaderMap,
) -> Result<Json<Option<Position>>, StatusCode> {
    if h.get(TOKEN_HEADER).and_then(|v| v.to_str().ok()) != Some("travel-token") {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(Json(next.lock().unwrap().clone()))
}

async fn stand_in() -> (String, Next) {
    let next: Next = Arc::default();
    let app = Router::new()
        .route(POSITION, get(position))
        .with_state(Arc::clone(&next));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, next)
}

fn fix(lat: f64, taken_at: i64) -> Position {
    Position {
        lat,
        lon: -0.1,
        accuracy_m: Some(8.0),
        taken_at,
    }
}

#[tokio::test]
async fn the_position_is_read_with_travels_token_and_kept_newest_first() {
    let (pool, _guard) = common::setup(OWNER).await;
    let (url, next) = stand_in().await;
    let http = reqwest::Client::new();
    let right = HealthConfig {
        url: url.clone(),
        token: "travel-token".into(),
    };
    let health = Health {
        http: &http,
        cfg: &right,
    };
    let kept = || travel::position::last(&pool, OWNER);

    // Health has none: nothing kept, and no error.
    pull_position(&pool, &health, OWNER).await.unwrap();
    assert_eq!(kept().await.unwrap(), None);

    *next.lock().unwrap() = Some(fix(51.5, 1_900_000_060));
    pull_position(&pool, &health, OWNER).await.unwrap();
    assert_eq!(kept().await.unwrap().unwrap().at.lat, 51.5);

    // A newer one does, and the one before it is kept beside it, each with
    // how far off it may be.
    *next.lock().unwrap() = Some(fix(51.6, 1_900_000_120));
    pull_position(&pool, &health, OWNER).await.unwrap();
    let track = travel::position::track(&pool, OWNER)
        .await
        .unwrap()
        .unwrap();
    let before = track.before.expect("the fix before");
    assert_eq!((track.last.at.lat, before.at.lat), (51.6, 51.5));
    assert_eq!(before.taken.timestamp(), 1_900_000_060);
    assert_eq!(before.accuracy_m, Some(8.0));

    // An older fix does not replace it.
    *next.lock().unwrap() = Some(fix(51.4, 1_900_000_000));
    pull_position(&pool, &health, OWNER).await.unwrap();
    assert_eq!(kept().await.unwrap().unwrap().at.lat, 51.6);

    // A wrong token is health's refusal, said as an error.
    let wrong = HealthConfig {
        url,
        token: "guess".into(),
    };
    let refused = Health {
        http: &http,
        cfg: &wrong,
    };
    assert!(pull_position(&pool, &refused, OWNER).await.is_err());
}
