//! A ticket PDF as the mail carried it: listed and served for the message's
//! owner, and for nobody else. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine as _;
use chrono::Utc;
use http_body_util::BodyExt;
use tower::ServiceExt;
use travel::config::Config;
use travel::gmail::Message;
use travel::gmail::sync::store;
use travel::routes;
use travel::routes::pdfs::attached;
use travel::session::{self, UserSession};
use travel::state::AppState;

const OWNER: &str = "pdf-owner";
const OTHER: &str = "pdf-other";
const SECRET: &str = "test-session-secret-at-least-32-chars!";
const PDF: &[u8] = b"%PDF-1.4\n% an invented ticket\n%%EOF\n";

/// A booking email with a PDF ticket and a logo, as rail operators send them.
fn email() -> Vec<u8> {
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    format!(
        "From: Rail <tickets@rail.example>\r\nSubject: Your tickets\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"B\"\r\n\r\n\
         --B\r\nContent-Type: text/plain\r\n\r\nYour tickets are attached.\r\n\
         --B\r\nContent-Type: image/png; name=\"logo.png\"\r\nContent-Transfer-Encoding: base64\r\n\
         Content-Disposition: attachment; filename=\"logo.png\"\r\n\r\n{}\r\n\
         --B\r\nContent-Type: application/pdf; name=\"TESTAA.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\
         Content-Disposition: attachment; filename=\"TESTAA.pdf\"\r\n\r\n{}\r\n--B--\r\n",
        b64(b"\x89PNG not really"),
        b64(PDF)
    )
    .into_bytes()
}

#[test]
fn only_the_pdfs_are_offered_decoded() {
    let found = attached(&email());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0.as_deref(), Some("TESTAA.pdf"));
    assert_eq!(found[0].1, PDF);
}

async fn get(
    app: &axum::Router,
    pool: &sqlx::MySqlPool,
    user: &str,
    path: &str,
) -> (StatusCode, Vec<u8>, Option<String>) {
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
    let status = res.status();
    let kind = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    (
        status,
        res.into_body().collect().await.unwrap().to_bytes().to_vec(),
        kind,
    )
}

#[tokio::test]
async fn the_owner_gets_the_pdf_and_nobody_else_does() {
    let (pool, _guard) = common::setup(OWNER).await;
    common::clean(&pool, OTHER).await;
    let id = store(
        &pool,
        OWNER,
        &Message {
            id: "p1".into(),
            received_at: Utc::now(),
            raw: email(),
        },
    )
    .await
    .unwrap();
    let cfg = Config {
        gmail: Some(gmail_link::gmail(OWNER)),
        session_secret: SECRET.into(),
        ..app_config::config()
    };
    let app = routes::router(AppState::new(pool.clone(), cfg, reqwest::Client::new()));

    let (status, body, _) = get(&app, &pool, OWNER, &format!("/api/messages/{id}/pdfs")).await;
    assert_eq!(status, StatusCode::OK);
    let list: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(list[0]["name"], "TESTAA.pdf");

    let (status, body, kind) = get(&app, &pool, OWNER, &format!("/api/messages/{id}/pdfs/0")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kind.as_deref(), Some("application/pdf"));
    assert_eq!(body, PDF);

    assert_eq!(
        get(&app, &pool, OWNER, &format!("/api/messages/{id}/pdfs/1"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&app, &pool, OTHER, &format!("/api/messages/{id}/pdfs/0"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&app, &pool, OTHER, &format!("/api/messages/{id}/pdfs"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
