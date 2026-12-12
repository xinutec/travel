//! Tickets behind a stored message's link: fetched once, kept, read, and
//! shown with the itinerary. A stand-in serves the document; the stub
//! extractor reads it. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::{Duration, Utc};
use travel::config::Config;
use travel::documents;
use travel::state::AppState;

const OWNER: &str = "documents-owner";

#[derive(Default)]
struct Stand {
    asks: AtomicU32,
    down: AtomicBool,
}

async fn pass(State(s): State<Arc<Stand>>) -> Response {
    s.asks.fetch_add(1, Ordering::SeqCst);
    if s.down.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "down").into_response();
    }
    // The stub extractor reads anything saying TICKETS as the fixture's legs.
    (
        [("content-type", "application/vnd.apple.pkpass")],
        "TICKETS",
    )
        .into_response()
}

async fn stand_in() -> (String, Arc<Stand>) {
    let s = Arc::new(Stand::default());
    let app = Router::new()
        .route("/apple-wallet/tickets/{id}", get(pass))
        .with_state(Arc::clone(&s));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), s)
}

fn app(pool: sqlx::MySqlPool) -> AppState {
    let cfg = Config {
        gmail: Some(gmail_link::gmail(OWNER)),
        extractor: format!(
            "{}/tests/fixtures/stub-extractor.sh",
            env!("CARGO_MANIFEST_DIR")
        ),
        ..app_config::config()
    };
    AppState::new(pool, cfg, reqwest::Client::new())
}

#[tokio::test]
async fn a_ticket_behind_a_link_is_fetched_once_read_and_shown() {
    let (pool, _guard) = common::setup(OWNER).await;
    let (base, stand) = stand_in().await;
    let app = app(pool.clone());
    let links = vec![format!("{base}/apple-wallet/tickets/TEST1")];
    let now = Utc::now();

    assert_eq!(
        documents::fetch(
            &app,
            "v1",
            OWNER,
            travel::ids::SourceMessageId(42),
            &links,
            now
        )
        .await
        .unwrap(),
        1
    );
    // Held: not fetched again.
    assert_eq!(
        documents::fetch(
            &app,
            "v1",
            OWNER,
            travel::ids::SourceMessageId(42),
            &links,
            now
        )
        .await
        .unwrap(),
        0
    );
    assert_eq!(stand.asks.load(Ordering::SeqCst), 1);

    let legs = travel::trips::legs(&pool, OWNER).await.unwrap();
    assert_eq!(legs.len(), 2, "the fixture's two legs, from the document");
    assert!(
        legs.iter()
            .all(|l| l.messages.contains(&travel::ids::SourceMessageId(42))),
        "cited by the message it came from"
    );
}

#[tokio::test]
async fn a_failed_fetch_is_recorded_and_tried_again_only_after_a_day() {
    let (pool, _guard) = common::setup(OWNER).await;
    let (base, stand) = stand_in().await;
    stand.down.store(true, Ordering::SeqCst);
    let app = app(pool.clone());
    let links = vec![format!("{base}/apple-wallet/tickets/TEST2")];
    let now = Utc::now();

    documents::fetch(
        &app,
        "v1",
        OWNER,
        travel::ids::SourceMessageId(43),
        &links,
        now,
    )
    .await
    .unwrap();
    let error: Option<String> =
        sqlx::query_scalar("SELECT fetch_error FROM document WHERE user_id = ?")
            .bind(OWNER)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(error.unwrap().contains("503"));

    stand.down.store(false, Ordering::SeqCst);
    documents::fetch(
        &app,
        "v1",
        OWNER,
        travel::ids::SourceMessageId(43),
        &links,
        now + Duration::hours(2),
    )
    .await
    .unwrap();
    assert_eq!(stand.asks.load(Ordering::SeqCst), 1, "not within a day");
    documents::fetch(
        &app,
        "v1",
        OWNER,
        travel::ids::SourceMessageId(43),
        &links,
        now + Duration::hours(25),
    )
    .await
    .unwrap();
    assert_eq!(stand.asks.load(Ordering::SeqCst), 2);
    assert_eq!(travel::trips::legs(&pool, OWNER).await.unwrap().len(), 2);
}
