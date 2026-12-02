//! A message stored, read by the extractor, and seen through the API: the
//! itinerary for its owner, the unread list for what held nothing, and nothing
//! at all for anyone else. Needs the gate's MariaDB.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::Utc;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;
use travel::config::{Config, GmailConfig};
use travel::gmail::Message;
use travel::gmail::sync::{extract_one, stale, store};
use travel::routes;
use travel::session::{self, UserSession};
use travel::state::AppState;

const OWNER: &str = "trip-owner";
const OTHER: &str = "trip-other";
const SECRET: &str = "test-session-secret-at-least-32-chars!";

fn stub() -> String {
    format!(
        "{}/tests/fixtures/stub-extractor.sh",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn app(pool: sqlx::MySqlPool) -> axum::Router {
    let cfg = Config {
        database_url: "unused".into(),
        bind_addr: "0.0.0.0:0".into(),
        static_dir: None,
        gmail: Some(GmailConfig {
            owner: OWNER.into(),
            client_id: "id".into(),
            client_secret: "secret".into(),
            refresh_token: "token".into(),
            query: "from:rail.example".into(),
            backfill_days: 30,
        }),
        google_token_url: "http://127.0.0.1:1/".into(),
        gmail_base_url: "http://127.0.0.1:1/".into(),
        extractor: stub(),
        session_secret: SECRET.into(),
        nc_base_url: "https://nc.example".into(),
        nc_client_id: "c".into(),
        nc_client_secret: "s".into(),
        nc_redirect_uri: "https://travel.example/auth/callback".into(),
        dev_login_user: None,
    };
    routes::router(AppState::new(pool, cfg, reqwest::Client::new()))
}

async fn get(app: &axum::Router, pool: &sqlx::MySqlPool, user: &str, path: &str) -> Value {
    let cookie = session::create_session(
        pool,
        SECRET,
        &UserSession {
            user_id: user.into(),
            display_name: user.into(),
        },
    )
    .await
    .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::get(path)
                .header(header::COOKIE, format!("{}={cookie}", session::COOKIE_NAME))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK, "{path}");
    serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

fn message(id: &str, body: &str) -> Message {
    Message {
        id: id.into(),
        received_at: Utc::now(),
        raw: format!("From: Rail <tickets@rail.example>\r\nSubject: {body}\r\n\r\n{body}\r\n")
            .into_bytes(),
    }
}

#[tokio::test]
async fn stored_mail_becomes_the_owners_itinerary_and_nobody_elses() {
    let (pool, _guard) = common::setup(OWNER).await;
    common::clean(&pool, OTHER).await;

    let tickets = store(&pool, OWNER, &message("m1", "Your TICKETS"))
        .await
        .unwrap();
    let survey = store(&pool, OWNER, &message("m2", "How was your trip?"))
        .await
        .unwrap();
    let review = store(&pool, OWNER, &message("m4", "Please REVIEW your stay"))
        .await
        .unwrap();
    assert!(
        store(&pool, OWNER, &message("m1", "again")).await.is_err(),
        "one row per Gmail id"
    );

    for id in [tickets, survey, review] {
        assert!(extract_one(&pool, &stub(), "stub 1", id).await.unwrap());
    }
    assert!(stale(&pool, OWNER, "stub 1").await.unwrap().is_empty());
    assert_eq!(
        stale(&pool, OWNER, "stub 2").await.unwrap().len(),
        3,
        "an upgrade re-reads all"
    );

    let app = app(pool.clone());
    let legs = get(&app, &pool, OWNER, "/api/itinerary").await;
    assert_eq!(legs.as_array().unwrap().len(), 2, "{legs}");
    assert_eq!(legs[1]["seat"], "Coach 28, seat 21");

    // The message that held nothing and the one that held only markup: neither
    // shows on Trips, so neither may vanish from this list.
    let unread = get(&app, &pool, OWNER, "/api/unread").await;
    let subjects: Vec<&str> = unread
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["subject"].as_str().unwrap())
        .collect();
    assert_eq!(subjects.len(), 2, "{unread}");
    assert!(subjects.contains(&"How was your trip?"));
    assert!(subjects.contains(&"Please REVIEW your stay"));
    assert!(
        unread
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["error"].is_null())
    );

    let status = get(&app, &pool, OWNER, "/api/gmail").await;
    assert_eq!(status["linked"], true);
    assert_eq!(status["messages"], 3);

    assert_eq!(
        get(&app, &pool, OTHER, "/api/itinerary").await,
        Value::Array(vec![])
    );
    assert_eq!(
        get(&app, &pool, OTHER, "/api/unread").await,
        Value::Array(vec![])
    );
    assert_eq!(get(&app, &pool, OTHER, "/api/gmail").await["linked"], false);
}

#[tokio::test]
async fn a_failed_read_is_kept_with_its_reason() {
    let (pool, _guard) = common::setup(OWNER).await;
    let id = store(&pool, OWNER, &message("m3", "TICKETS"))
        .await
        .unwrap();
    assert!(
        !extract_one(&pool, "/nonexistent/extractor", "v", id)
            .await
            .unwrap()
    );
    // A failure is no verdict on the message: the same extractor tries again.
    assert_eq!(stale(&pool, OWNER, "v").await.unwrap(), vec![id]);
    let app = app(pool.clone());
    let unread = get(&app, &pool, OWNER, "/api/unread").await;
    assert_eq!(unread.as_array().unwrap().len(), 1);
    assert!(
        unread[0]["error"]
            .as_str()
            .unwrap()
            .contains("/nonexistent/extractor")
    );
}
