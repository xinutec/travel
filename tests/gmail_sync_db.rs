//! A whole sync run against a stand-in Gmail: search, fetch, store, extract,
//! and the mark that says how far it got. Needs the gate's MariaDB.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use travel::config::{Config, GmailConfig};
use travel::gmail::sync::{run, synced_through};
use travel::state::AppState;

const OWNER: &str = "sync-owner";

/// What the stand-in has seen and serves.
#[derive(Default)]
struct Google {
    /// The `q` of every search, so a test can read the window it asked for.
    searches: std::sync::Mutex<Vec<String>>,
    /// How many times message `m2` was asked for; the first is refused.
    m2_asks: AtomicU32,
}

fn raw(subject: &str) -> String {
    let msg =
        format!("From: Rail <tickets@rail.example>\r\nSubject: {subject}\r\n\r\n{subject}\r\n");
    base64::engine::general_purpose::URL_SAFE.encode(msg)
}

async fn token() -> impl IntoResponse {
    axum::Json(serde_json::json!({"access_token": "stand-in"}))
}

async fn search(
    State(g): State<Arc<Google>>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    g.searches
        .lock()
        .unwrap()
        .push(q.get("q").cloned().unwrap_or_default());
    // Newest first, as Gmail lists.
    axum::Json(serde_json::json!({"messages": [{"id": "m2"}, {"id": "m1"}]}))
}

async fn message(State(g): State<Arc<Google>>, Path(id): Path<String>) -> Response {
    if id == "m2" && g.m2_asks.fetch_add(1, Ordering::SeqCst) == 0 {
        // Gmail's per-user quota answer, with a one-second wait asked for.
        let mut h = HeaderMap::new();
        h.insert("retry-after", "1".parse().unwrap());
        let body = r#"{"error":{"code":403,"errors":[{"reason":"rateLimitExceeded"}]}}"#;
        return (StatusCode::FORBIDDEN, h, body).into_response();
    }
    let (subject, millis) = match id.as_str() {
        "m1" => ("Your TICKETS", "1890000000000"),
        _ => ("Please REVIEW your stay", "1890000600000"),
    };
    axum::Json(serde_json::json!({"id": id, "raw": raw(subject), "internalDate": millis}))
        .into_response()
}

async fn stand_in() -> (String, Arc<Google>) {
    let g = Arc::new(Google::default());
    let app = Router::new()
        .route("/token", post(token))
        .route("/messages", get(search))
        .route("/messages/{id}", get(message))
        .with_state(Arc::clone(&g));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/"), g)
}

fn state(pool: sqlx::MySqlPool, base: &str) -> (AppState, GmailConfig) {
    let gmail = GmailConfig {
        owner: OWNER.into(),
        client_id: "id".into(),
        client_secret: "secret".into(),
        refresh_token: "token".into(),
        query: "from:rail.example".into(),
        backfill_days: 30,
    };
    let cfg = Config {
        database_url: "unused".into(),
        bind_addr: "0.0.0.0:0".into(),
        static_dir: None,
        gmail: Some(gmail.clone()),
        google_token_url: format!("{base}token"),
        gmail_base_url: base.to_string(),
        extractor: format!(
            "{}/tests/fixtures/stub-extractor.sh",
            env!("CARGO_MANIFEST_DIR")
        ),
        session_secret: "test-session-secret-at-least-32-chars!".into(),
        nc_base_url: "https://nc.example".into(),
        nc_client_id: "c".into(),
        nc_client_secret: "s".into(),
        nc_redirect_uri: "https://travel.example/auth/callback".into(),
        dev_login_user: None,
    };
    (AppState::new(pool, cfg, reqwest::Client::new()), gmail)
}

#[tokio::test]
async fn a_run_waits_out_the_quota_stores_and_reads_everything_then_moves_its_mark() {
    let (pool, _guard) = common::setup(OWNER).await;
    let (base, google) = stand_in().await;
    let (app, gmail) = state(pool.clone(), &base);

    let first = run(&app, &gmail, |_, _| {}).await.expect("first run");
    assert_eq!((first.found, first.stored, first.extracted), (2, 2, 2));
    assert_eq!(
        google.m2_asks.load(Ordering::SeqCst),
        2,
        "refused once, then fetched"
    );

    // Stored oldest first, each read; the mark is the newest received time.
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT gmail_id, extracted FROM source_message WHERE user_id = ? ORDER BY id",
    )
    .bind(OWNER)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["m1", "m2"]
    );
    assert!(
        rows.iter()
            .all(|r| r.1.as_deref().is_some_and(|e| e.starts_with('['))),
        "every message read: {rows:?}"
    );
    let mark = synced_through(&pool, OWNER).await.unwrap().expect("marked");
    assert_eq!(mark.timestamp(), 1_890_000_600);

    // A second run finds the same two and stores nothing, searching from a
    // day behind the mark.
    let second = run(&app, &gmail, |_, _| {}).await.expect("second run");
    assert_eq!((second.found, second.stored), (2, 0));
    let searches = google.searches.lock().unwrap().clone();
    assert_eq!(searches.len(), 2);
    assert!(searches[0].starts_with("(from:rail.example) after:"));
    assert_eq!(
        searches[1],
        format!("(from:rail.example) after:{}", 1_890_000_600 - 86_400)
    );
}
