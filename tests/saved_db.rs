//! The owner's places are theirs to set, read and clear; nobody else has any.
//! Home and work are kept apart. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;
use travel::config::Config;
use travel::saved::{Role, SavedPlace};
use travel::session::{self, UserSession};
use travel::state::AppState;

const OWNER: &str = "saved-owner";
const OTHER: &str = "saved-other";
const SECRET: &str = "test-session-secret-at-least-32-chars!";

async fn call(
    app: &axum::Router,
    pool: &sqlx::MySqlPool,
    user: &str,
    method: &str,
    uri: &str,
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
        .uri(uri)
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

async fn forget(pool: &sqlx::MySqlPool) {
    sqlx::query("DELETE FROM saved_place WHERE user_id IN (?, ?)")
        .bind(OWNER)
        .bind(OTHER)
        .execute(pool)
        .await
        .unwrap();
}

const HOME: &str = "/api/saved/home";
const WORK: &str = "/api/saved/work";

#[tokio::test]
async fn the_owner_sets_reads_and_clears_places_and_nobody_else_has_any() {
    let (pool, _guard) = common::setup(OWNER).await;
    common::clean(&pool, OTHER).await;
    forget(&pool).await;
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
        call(&app, &pool, OWNER, "GET", HOME, None).await,
        (StatusCode::OK, "null".into())
    );
    let home = r#"{"label":"1 Example Road, Camden","lat":51.54,"lon":-0.14}"#;
    let work = r#"{"label":"2 Example Square, King's Cross","lat":51.53,"lon":-0.12}"#;
    for (uri, body) in [(HOME, home), (WORK, work)] {
        assert_eq!(
            call(&app, &pool, OWNER, "PUT", uri, Some(body)).await.0,
            StatusCode::NO_CONTENT
        );
    }
    let (status, body) = call(&app, &pool, OWNER, "GET", HOME, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("1 Example Road, Camden"), "{body}");
    // Work is its own place, not home's.
    let (_, body) = call(&app, &pool, OWNER, "GET", WORK, None).await;
    assert!(body.contains("2 Example Square"), "{body}");

    // Nonsense is refused, as is a role there is none of; another user
    // neither sees nor sets one.
    let nowhere = r#"{"label":"x","lat":123,"lon":0}"#;
    assert_eq!(
        call(&app, &pool, OWNER, "PUT", HOME, Some(nowhere)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, &pool, OWNER, "GET", "/api/saved/gym", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, &pool, OTHER, "GET", HOME, None).await,
        (StatusCode::OK, "null".into())
    );
    assert_eq!(
        call(&app, &pool, OTHER, "PUT", HOME, Some(home)).await.0,
        StatusCode::BAD_REQUEST
    );

    // Clearing home leaves work.
    assert_eq!(
        call(&app, &pool, OWNER, "DELETE", HOME, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(call(&app, &pool, OWNER, "GET", HOME, None).await.1, "null");
    assert!(
        call(&app, &pool, OWNER, "GET", WORK, None)
            .await
            .1
            .contains("2 Example Square")
    );
}

const DOWNING: &str = include_str!("fixtures/transitous/geocode_downing.json");

async fn reverse() -> ([(&'static str, &'static str); 1], &'static str) {
    ([("content-type", "application/json")], DOWNING)
}

#[tokio::test]
async fn a_place_is_pinned_where_the_phone_is_and_named_after_its_street() {
    let (pool, _guard) = common::setup(OWNER).await;
    forget(&pool).await;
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
        Request::put("/api/pin/work")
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
    let work = || travel::saved::get(&pool, OWNER, Role::Work);
    let h = work().await.unwrap().unwrap();
    // A first place is named after the nearest address.
    assert!(h.label.starts_with("10 Downing Street"), "{}", h.label);
    // The phone's position itself, not the named place's.
    assert_eq!((h.lat, h.lon), (51.50351, -0.12781));

    // Pinned again with a name already given: the name stays.
    travel::saved::set(
        &pool,
        OWNER,
        Role::Work,
        &SavedPlace {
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
    let h = work().await.unwrap().unwrap();
    assert_eq!(h.label, "1 Example Road");
    // Only the role pinned was touched.
    assert_eq!(
        travel::saved::get(&pool, OWNER, Role::Home).await.unwrap(),
        None
    );
}
