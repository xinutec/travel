//! Router-level tests that need no database: they drive the app via
//! `oneshot` and exercise paths that return before touching the pool (healthz,
//! auth rejection). The pool is created lazily so no DB connection is made —
//! these run in a plain `cargo test`.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;
use travel::config::Config;
use travel::routes;
use travel::state::AppState;

fn app() -> axum::Router {
    let pool = sqlx::mysql::MySqlPoolOptions::new()
        // connect_lazy never dials until a query runs; the tests below never
        // reach a query, so no MariaDB is required.
        .connect_lazy("mysql://unused:unused@127.0.0.1:1/unused")
        .expect("lazy pool");
    let cfg = Config {
        database_url: "unused".into(),
        bind_addr: "0.0.0.0:0".into(),
        static_dir: None,
        gmail: None,
        google_token_url: "http://127.0.0.1:1/".into(),
        gmail_base_url: "http://127.0.0.1:1/".into(),
        extractor: "/nonexistent".into(),
        session_secret: "test-session-secret".into(),
        nc_base_url: "https://nc.example".into(),
        nc_client_id: "test-client".into(),
        nc_client_secret: "test-secret".into(),
        nc_redirect_uri: "https://travel.example/auth/callback".into(),
        dev_login_user: None,
    };
    routes::router(AppState::new(pool, cfg, reqwest::Client::new()))
}

#[tokio::test]
async fn healthz_ok() {
    let res = app()
        .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

/// Every API path, as the router mounts it. A new endpoint goes here too.
const API: [(&str, &str); 5] = [
    ("GET", "/api/me"),
    ("GET", "/api/gmail"),
    ("POST", "/api/gmail/sync"),
    ("GET", "/api/itinerary"),
    ("GET", "/api/unread"),
];

/// Someone's trips are personal: nothing under /api answers without a
/// session, and the refusal comes before any query (the pool here is a dud).
#[tokio::test]
async fn every_api_endpoint_refuses_a_request_without_a_session() {
    for (method, path) in API {
        let res = app()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"username":"someone"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{method} {path}");
    }
}

/// `/readyz` reports 503 when the database cannot be reached.
///
/// The lazy pool above points at 127.0.0.1:1, where nothing listens, so this is
/// the real failure the probe exists to catch rather than a mocked one. It is
/// also the test that would have failed on the old handler: `/healthz` returned
/// the literal "ok" and could not distinguish a serving app from a wedged one,
/// so k8s readiness passed while every read 500'd.
#[tokio::test]
async fn readyz_is_503_when_the_database_is_unreachable() {
    let res = app()
        .oneshot(Request::get("/readyz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
}

/// Liveness stays shallow ON PURPOSE, and this test is what says so.
///
/// `/healthz` must keep answering 200 with the same dead pool that makes
/// `/readyz` fail above. Liveness failing on a database outage would restart the
/// app in a loop while the thing it depends on is down — the restart fixes
/// nothing and costs the recovery. Readiness is where "cannot serve" belongs,
/// because it stops traffic without killing the process.
#[tokio::test]
async fn healthz_stays_up_when_the_database_is_unreachable() {
    let res = app()
        .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}
