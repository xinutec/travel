//! A change of station is walked once against a stand-in Transitous, kept,
//! and shown with the train it leads to. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::extract::State;
use axum::routing::get;
use chrono::Utc;
use travel::config::Config;
use travel::state::AppState;

const OWNER: &str = "walk-owner";
const EST_NORD: &str = include_str!("fixtures/transitous/walk_est_nord.json");

/// An ICE into Paris Est, then a Eurostar from Gare du Nord, both placed.
const BOOKED: &str = r#"[
 {"@type": "TrainReservation", "reservationNumber": "TESTW1",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "ICE 9999",
    "departureStation": {"@type": "TrainStation", "name": "Karlsruhe Hbf", "geo": {"latitude": 48.9935, "longitude": 8.4022}},
    "arrivalStation": {"@type": "TrainStation", "name": "Paris Est", "geo": {"latitude": 48.8768, "longitude": 2.3591}},
    "departureTime": {"@type": "QDateTime", "@value": "2099-03-07T12:00:00+01:00"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2099-03-07T14:50:00+01:00"}}},
 {"@type": "TrainReservation", "reservationNumber": "TESTW2",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "9998", "provider": {"@type": "Organization", "name": "Eurostar"},
    "departureStation": {"@type": "TrainStation", "name": "Paris Gare du Nord", "geo": {"latitude": 48.8809, "longitude": 2.3553}},
    "arrivalStation": {"@type": "TrainStation", "name": "London St Pancras", "geo": {"latitude": 51.53, "longitude": -0.125}},
    "departureTime": {"@type": "QDateTime", "@value": "2099-03-07T17:06:00+01:00"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2099-03-07T18:30:00+00:00"}}}]"#;

#[derive(Default)]
struct Stand {
    asked: AtomicU32,
}

async fn plan(State(s): State<Arc<Stand>>) -> ([(&'static str, &'static str); 1], &'static str) {
    s.asked.fetch_add(1, Ordering::SeqCst);
    ([("content-type", "application/json")], EST_NORD)
}

#[tokio::test]
async fn a_change_of_station_is_walked_once_and_shown_with_the_next_train() {
    let (pool, _guard) = common::setup(OWNER).await;
    sqlx::query(
        "DELETE FROM walk_route WHERE from_name = 'Paris Est' AND to_name = 'Paris Gare du Nord'",
    )
    .execute(&pool)
    .await
    .unwrap();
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

    let stand = Arc::new(Stand::default());
    let app = Router::new()
        .route("/api/v5/plan", get(plan))
        .with_state(Arc::clone(&stand));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = AppState::new(
        pool.clone(),
        Config {
            gmail: Some(gmail_link::gmail(OWNER)),
            transitous_base_url: base,
            ..app_config::config()
        },
        reqwest::Client::new(),
    );

    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(travel::walks::ensure(&state, &legs).await.unwrap(), 1);
    // Kept: not asked again.
    assert_eq!(travel::walks::ensure(&state, &legs).await.unwrap(), 0);
    assert_eq!(stand.asked.load(Ordering::SeqCst), 1);

    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(legs[0].walk, None, "the first train is reached from home");
    let w = legs[1]
        .walk
        .as_ref()
        .expect("the Eurostar is reached on foot");
    assert_eq!((w.from.as_str(), w.minutes), ("Paris Est", 11));
}
