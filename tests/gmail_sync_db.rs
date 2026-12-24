//! A whole sync run against a stand-in Gmail: search, fetch, store, extract,
//! and the mark that says how far it got. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use travel::config::{Config, GmailConfig};
use travel::gmail::sync::run;
use travel::state::AppState;

const OWNER: &str = "sync-owner";

/// What the stand-in has seen and serves.
#[derive(Default)]
struct Google {
    /// The `q` of every search, so a test can read the window it asked for.
    searches: std::sync::Mutex<Vec<String>>,
    /// How many times message `m2` was asked for; the first is refused.
    m2_asks: AtomicU32,
    /// Access tokens handed out, `token-1`, `token-2`, …
    tokens: AtomicU32,
    /// Whether `token-1` expires after the first message, as an hour-old
    /// token does in a long run.
    first_token_expires: bool,
}

fn raw(subject: &str) -> String {
    let msg =
        format!("From: Rail <tickets@rail.example>\r\nSubject: {subject}\r\n\r\n{subject}\r\n");
    base64::engine::general_purpose::URL_SAFE.encode(msg)
}

async fn token(State(g): State<Arc<Google>>) -> impl IntoResponse {
    let n = g.tokens.fetch_add(1, Ordering::SeqCst) + 1;
    axum::Json(serde_json::json!({"access_token": format!("token-{n}")}))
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

async fn message(
    State(g): State<Arc<Google>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if g.first_token_expires && id == "m2" && bearer == "Bearer token-1" {
        return (StatusCode::UNAUTHORIZED, r#"{"error":{"code":401}}"#).into_response();
    }
    if !g.first_token_expires && id == "m2" && g.m2_asks.fetch_add(1, Ordering::SeqCst) == 0 {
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

async fn stand_in(first_token_expires: bool) -> (String, Arc<Google>) {
    let g = Arc::new(Google {
        first_token_expires,
        ..Google::default()
    });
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
    let gmail = gmail_link::gmail(OWNER);
    let cfg = Config {
        gmail: Some(gmail.clone()),
        google_token_url: format!("{base}token"),
        gmail_base_url: base.to_string(),
        extractor: format!(
            "{}/tests/fixtures/stub-extractor.sh",
            env!("CARGO_MANIFEST_DIR")
        ),
        ..app_config::config()
    };
    (AppState::new(pool, cfg, reqwest::Client::new()), gmail)
}

#[tokio::test]
async fn a_run_waits_out_the_quota_stores_and_reads_everything_then_moves_its_mark() {
    let (pool, _guard) = common::setup(OWNER).await;
    let (base, google) = stand_in(false).await;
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
    let mark: Option<chrono::NaiveDateTime> =
        sqlx::query_scalar("SELECT synced_through FROM gmail_account WHERE user_id = ?")
            .bind(OWNER)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        mark.map(|m| m.and_utc().timestamp()),
        Some(1_890_000_600),
        "the mark is the newest received time"
    );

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

    // A sender added: the next run reads the whole window again, and stores
    // only what it had not.
    let wider = GmailConfig {
        query: "from:(rail.example OR more.example)".into(),
        ..gmail.clone()
    };
    let third = run(&app, &wider, |_, _| {}).await.expect("third run");
    assert_eq!(third.stored, 0);
    let searches = google.searches.lock().unwrap().clone();
    let window = searches[2]
        .rsplit_once("after:")
        .unwrap()
        .1
        .parse::<i64>()
        .unwrap();
    assert!(
        window < 1_890_000_600 - 86_400 * 300,
        "back over the backfill window, not from the mark: {}",
        searches[2]
    );
    // And the run after that, with the same search, from the mark again.
    run(&app, &wider, |_, _| {}).await.expect("fourth run");
    let last = google.searches.lock().unwrap().last().unwrap().clone();
    assert!(
        last.ends_with(&format!("after:{}", 1_890_000_600 - 86_400)),
        "{last}"
    );
}

#[tokio::test]
async fn a_token_that_expires_mid_run_is_replaced_and_the_run_finishes() {
    let (pool, _guard) = common::setup(OWNER).await;
    let (base, google) = stand_in(true).await;
    let (app, gmail) = state(pool.clone(), &base);

    let out = run(&app, &gmail, |_, _| {}).await.expect("run");
    assert_eq!((out.found, out.stored), (2, 2));
    assert_eq!(
        google.tokens.load(Ordering::SeqCst),
        2,
        "one fresh token, no more"
    );
}
