//! Home is the owner's to set, read and clear; nobody else has one. Needs the
//! gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;
use travel::config::Config;
use travel::session::{self, UserSession};
use travel::state::AppState;

const OWNER: &str = "home-owner";
const OTHER: &str = "home-other";
const SECRET: &str = "test-session-secret-at-least-32-chars!";

async fn call(
    app: &axum::Router,
    pool: &sqlx::MySqlPool,
    user: &str,
    method: &str,
    body: Option<&str>,
) -> (StatusCode, String) {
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
    let mut req = Request::builder()
        .method(method)
        .uri("/api/home")
        .header(header::COOKIE, format!("{}={cookie}", session::COOKIE_NAME));
    if body.is_some() {
        req = req.header(header::CONTENT_TYPE, "application/json");
    }
    let res = app
        .clone()
        .oneshot(
            req.body(Body::from(body.unwrap_or("").to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn the_owner_sets_reads_and_clears_home_and_nobody_else_has_one() {
    let (pool, _guard) = common::setup(OWNER).await;
    common::clean(&pool, OTHER).await;
    sqlx::query("DELETE FROM home WHERE user_id IN (?, ?)")
        .bind(OWNER)
        .bind(OTHER)
        .execute(&pool)
        .await
        .unwrap();
    let app = travel::routes::router(AppState::new(
        pool.clone(),
        Config {
            gmail: Some(gmail_link::gmail(OWNER)),
            session_secret: SECRET.into(),
            ..app_config::config()
        },
        reqwest::Client::new(),
    ));

    assert_eq!(
        call(&app, &pool, OWNER, "GET", None).await,
        (StatusCode::OK, "null".into())
    );
    let home = r#"{"label":"1 Example Road, Camden","lat":51.54,"lon":-0.14}"#;
    assert_eq!(
        call(&app, &pool, OWNER, "PUT", Some(home)).await.0,
        StatusCode::NO_CONTENT
    );
    let (status, body) = call(&app, &pool, OWNER, "GET", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("1 Example Road, Camden"), "{body}");

    // Nonsense is refused; another user neither sees nor sets one.
    let nowhere = r#"{"label":"x","lat":123,"lon":0}"#;
    assert_eq!(
        call(&app, &pool, OWNER, "PUT", Some(nowhere)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, &pool, OTHER, "GET", None).await,
        (StatusCode::OK, "null".into())
    );
    assert_eq!(
        call(&app, &pool, OTHER, "PUT", Some(home)).await.0,
        StatusCode::BAD_REQUEST
    );

    assert_eq!(
        call(&app, &pool, OWNER, "DELETE", None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(call(&app, &pool, OWNER, "GET", None).await.1, "null");
}

const DOWNING: &str = include_str!("fixtures/transitous/geocode_downing.json");

async fn reverse() -> ([(&'static str, &'static str); 1], &'static str) {
    ([("content-type", "application/json")], DOWNING)
}

#[tokio::test]
async fn home_is_pinned_where_the_phone_is_and_named_after_its_street() {
    let (pool, _guard) = common::setup(OWNER).await;
    sqlx::query("DELETE FROM home WHERE user_id = ?")
        .bind(OWNER)
        .execute(&pool)
        .await
        .unwrap();
    let stand = axum::Router::new().route("/api/v1/reverse-geocode", axum::routing::get(reverse));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, stand).await.unwrap() });
    let app = travel::routes::router(AppState::new(
        pool.clone(),
        Config {
            gmail: Some(gmail_link::gmail(OWNER)),
            session_secret: SECRET.into(),
            transitous_base_url: base,
            ..app_config::config()
        },
        reqwest::Client::new(),
    ));
    let cookie = session::create_session(
        &pool,
        SECRET,
        &UserSession {
            user_id: OWNER.into(),
            display_name: OWNER.into(),
        },
    )
    .await
    .unwrap();
    let pin = || {
        Request::put("/api/pin-home")
            .header(header::COOKIE, format!("{}={cookie}", session::COOKIE_NAME))
            .body(Body::empty())
            .unwrap()
    };
    let place = |at: chrono::DateTime<chrono::Utc>| {
        sqlx::query(
            "REPLACE INTO last_position (user_id, lat, lon, taken_at, accuracy) VALUES (?, 51.50351, -0.12781, ?, 8)",
        )
        .bind(OWNER)
        .bind(at.naive_utc())
    };

    // An hour-old position says too little: refused.
    place(chrono::Utc::now() - chrono::Duration::hours(1))
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        app.clone().oneshot(pin()).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    place(chrono::Utc::now()).execute(&pool).await.unwrap();
    assert_eq!(
        app.clone().oneshot(pin()).await.unwrap().status(),
        StatusCode::OK
    );
    let h = travel::home::get(&pool, OWNER).await.unwrap().unwrap();
    // A first home is named after the nearest address.
    assert!(h.label.starts_with("10 Downing Street"), "{}", h.label);
    // The phone's position itself, not the named place's.
    assert_eq!((h.lat, h.lon), (51.50351, -0.12781));

    // Pinned again with a name already given: the name stays.
    travel::home::set(
        &pool,
        OWNER,
        &travel::home::Home {
            label: "1 Example Road".into(),
            ..h
        },
    )
    .await
    .unwrap();
    assert_eq!(
        app.clone().oneshot(pin()).await.unwrap().status(),
        StatusCode::OK
    );
    let h = travel::home::get(&pool, OWNER).await.unwrap().unwrap();
    assert_eq!(h.label, "1 Example Road");
}
