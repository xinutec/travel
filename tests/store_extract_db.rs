//! A message stored, read by the extractor, and seen through the API: the
//! itinerary for its owner, the unread list for what held nothing, and nothing
//! at all for anyone else. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine;
use chrono::Utc;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;
use travel::config::Config;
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
        gmail: Some(gmail_link::gmail(OWNER)),
        extractor: stub(),
        session_secret: SECRET.into(),
        ..app_config::config()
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

#[tokio::test]
async fn a_eurostar_confirmation_kitinerary_cannot_read_is_read_and_shown() {
    let (pool, _guard) = common::setup(OWNER).await;
    let html = include_str!("fixtures/eurostar_return.html");
    let raw = format!(
        "From: Eurostar <noreply@eurostar.com>\r\n\
         Subject: Booking confirmation | Thursday, 7 March 2030 - Reference: TESTZZ\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n{html}"
    );
    let id = store(
        &pool,
        OWNER,
        &Message {
            id: "m5".into(),
            received_at: Utc::now(),
            raw: raw.into_bytes(),
        },
    )
    .await
    .unwrap();
    // The stand-in extractor finds nothing in it, as kitinerary does.
    assert!(extract_one(&pool, &stub(), "stub 1", id).await.unwrap());

    let app = app(pool.clone());
    let legs = get(&app, &pool, OWNER, "/api/itinerary").await;
    let eurostar: Vec<_> = legs
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["provider"] == "Eurostar")
        .collect();
    assert_eq!(eurostar.len(), 2, "{legs}");
    assert_eq!(eurostar[0]["seat"], "Coach 3, seat 41");
    let unread = get(&app, &pool, OWNER, "/api/unread").await;
    assert!(
        unread
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["gmail_id"] != "m5")
    );
}

/// SWISS's confirmation says what is booked in a calendar file, sent as mail
/// sends files.
#[tokio::test]
async fn a_swiss_booking_is_read_from_its_calendar_file() {
    let (pool, _guard) = common::setup(OWNER).await;
    let calendar = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20300307T111000Z\r\n\
        DTEND:20300307T124000Z\r\nDESCRIPTION:Booking reference: TESTLX \\n Flight number: LX 9999 \
        \\n Departure - Date: 07 Mar 2030 \\n Time: 12:10 \\n From: Geneva (GVA) \\n Arrival \\n \
        Date: 07 Mar 2030 \\n Time: 13:40 \\n At: Rome (FCO) \\n\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let raw = format!(
        "From: SWISS Booking <booking@information.swiss.com>\r\n\
         Subject: Thank you for booking with us | From Geneva to Rome on 7 March 2030\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Thank you</p>\r\n\
         --b\r\nContent-Type: text/X-vCalendar\r\nContent-Transfer-Encoding: base64\r\n\
         Content-Disposition: attachment; filename=\"1_GVA-FCO.ics\"\r\n\r\n{}\r\n--b--\r\n",
        base64::engine::general_purpose::STANDARD.encode(calendar)
    );
    let id = store(
        &pool,
        OWNER,
        &Message {
            id: "m6".into(),
            received_at: Utc::now(),
            raw: raw.into_bytes(),
        },
    )
    .await
    .unwrap();
    assert!(extract_one(&pool, &stub(), "stub 1", id).await.unwrap());
    let legs = get(&app(pool.clone()), &pool, OWNER, "/api/itinerary").await;
    let flight = &legs[0];
    assert_eq!(flight["name"], "LX 9999", "{legs}");
    assert_eq!(flight["starts"]["utc"], "2030-03-07T11:10:00Z");
    assert_eq!(flight["be_there"]["utc"], "2030-03-07T09:10:00Z");
}

/// Alerts go to the owner, and Settings points them at the topic to
/// subscribe to; anyone else is told nothing is sent to them.
#[tokio::test]
async fn the_owner_is_pointed_at_the_alerts_topic_and_nobody_else_is() {
    let (pool, _guard) = common::setup(OWNER).await;
    let ntfy = |public_url: Option<&str>| {
        routes::router(AppState::new(
            pool.clone(),
            Config {
                gmail: Some(gmail_link::gmail(OWNER)),
                session_secret: SECRET.into(),
                ntfy: Some(travel::config::NtfyConfig {
                    url: "http://ntfy.invalid".into(),
                    token: "tk_test".into(),
                    public_url: public_url.map(String::from),
                }),
                ..app_config::config()
            },
            reqwest::Client::new(),
        ))
    };

    let named = ntfy(Some("https://alerts.example"));
    let owner = get(&named, &pool, OWNER, "/api/alerts").await;
    assert_eq!(owner["sends"], true);
    assert_eq!(owner["subscribe"], "https://alerts.example/travel");
    let other = get(&named, &pool, OTHER, "/api/alerts").await;
    assert_eq!(other["sends"], false);
    assert!(other["subscribe"].is_null());

    // Sent, but the server does not know where people subscribe.
    let unnamed = get(&ntfy(None), &pool, OWNER, "/api/alerts").await;
    assert_eq!(unnamed["sends"], true);
    assert!(unnamed["subscribe"].is_null());

    // No ntfy at all: nothing is sent.
    let none = get(&app(pool.clone()), &pool, OWNER, "/api/alerts").await;
    assert_eq!(none["sends"], false);
}
