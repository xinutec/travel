//! The way home, planned against a stand-in Transitous after a journey's last
//! train and shown with it until the server's own limit. Needs the gate's
//! MariaDB.

mod app_config;
mod common;
mod gmail_link;

use axum::Router;
use axum::routing::get;
use chrono::{DateTime, Duration, Utc};
use travel::config::Config;
use travel::saved::{Role, SavedPlace};
use travel::state::AppState;

const OWNER: &str = "homeward-owner";
const PLAN: &str = include_str!("fixtures/transitous/plan_home.json");

/// A Eurostar into St Pancras at 18:30Z on the fixture's day.
const BOOKED: &str = r#"[{"@type": "TrainReservation", "reservationNumber": "TESTHM",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "9999", "provider": {"@type": "Organization", "name": "Eurostar"},
    "departureStation": {"@type": "TrainStation", "name": "Paris Gare du Nord", "geo": {"latitude": 48.8809, "longitude": 2.3553}},
    "arrivalStation": {"@type": "TrainStation", "name": "London St Pancras", "geo": {"latitude": 51.5308, "longitude": -0.1238}},
    "departureTime": {"@type": "QDateTime", "@value": "2026-12-07T17:06:00+01:00"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2026-12-07T18:25:00+00:00"}}}]"#;

async fn plan() -> ([(&'static str, &'static str); 1], &'static str) {
    ([("content-type", "application/json")], PLAN)
}

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

#[tokio::test]
async fn the_way_home_is_planned_on_board_and_shown_until_the_servers_limit() {
    let (pool, _guard) = common::setup(OWNER).await;
    sqlx::query(
        "INSERT INTO source_message (user_id, gmail_id, received_at, sender, subject, raw, \
         extracted, extractor_version, extracted_at) VALUES (?, 'g1', ?, 's', 's', 'raw', ?, 'v', ?)",
    )
    .bind(OWNER)
    .bind(Utc::now().naive_utc())
    .bind(BOOKED)
    .bind(Utc::now().naive_utc())
    .execute(&pool)
    .await
    .unwrap();
    travel::saved::set(
        &pool,
        OWNER,
        Role::Home,
        &SavedPlace {
            label: "Example Road".into(),
            lat: 51.556,
            lon: -0.2796,
        },
    )
    .await
    .unwrap();
    let stand = Router::new().route("/api/v5/plan", get(plan));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, stand).await.unwrap() });
    let app = AppState::new(
        pool.clone(),
        Config {
            gmail: Some(gmail_link::gmail(OWNER)),
            transitous_base_url: base,
            ..app_config::config()
        },
        reqwest::Client::new(),
    );

    // Before the train leaves: nothing yet.
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(
        travel::homeward::plan_due(&app, OWNER, utc("2026-12-07T15:00:00Z"), &legs)
            .await
            .unwrap(),
        0
    );
    // On board: planned from the station.
    assert_eq!(
        travel::homeward::plan_due(&app, OWNER, utc("2026-12-07T17:30:00Z"), &legs)
            .await
            .unwrap(),
        1
    );
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    let way = legs[0]
        .home_way
        .as_ref()
        .expect("the way home joins the last train");
    assert_eq!(way.arrives, Some(utc("2026-12-07T19:16:00Z")));
    // Shown until three hours after the train arrives: the server says so.
    assert_eq!(
        way.until,
        Some(utc("2026-12-07T18:25:00Z") + Duration::hours(3))
    );
}
