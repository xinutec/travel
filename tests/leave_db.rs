//! When to leave, planned against a stand-in Transitous from the owner's last
//! position: planned near the time and shown with the leg, not asked again
//! within ten minutes, nothing from a stale position, and no plan at the
//! station. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;
mod history_rows;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::extract::State;
use axum::routing::get;
use chrono::{DateTime, Duration, Utc};
use travel::config::Config;
use travel::leave;
use travel::state::AppState;

const OWNER: &str = "leave-owner";
const PLAN: &str = include_str!("fixtures/transitous/plan.json");

/// A local train from Karlsruhe Hbf at 10:30Z, its station placed.
const BOOKED: &str = r#"[{"@type": "TrainReservation", "reservationNumber": "TESTLV",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "RE 9999",
    "departureStation": {"@type": "TrainStation", "name": "Karlsruhe Hbf",
      "geo": {"latitude": 48.9935, "longitude": 8.4011}},
    "arrivalStation": {"@type": "TrainStation", "name": "Offenburg"},
    "departureTime": {"@type": "QDateTime", "@value": "2026-12-06T11:30:00+01:00", "timezone": "Europe/Berlin"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2026-12-06T12:30:00+01:00", "timezone": "Europe/Berlin"}}}]"#;

#[derive(Default)]
struct Stand {
    plans: AtomicU32,
    /// Titles posted to the stand-in ntfy.
    told: std::sync::Mutex<Vec<String>>,
}

async fn ntfy(State(s): State<Arc<Stand>>, body: axum::Json<serde_json::Value>) {
    let title = body.0["title"].as_str().unwrap_or_default().to_string();
    s.told.lock().unwrap().push(title);
}

async fn plan(State(s): State<Arc<Stand>>) -> ([(&'static str, &'static str); 1], &'static str) {
    s.plans.fetch_add(1, Ordering::SeqCst);
    ([("content-type", "application/json")], PLAN)
}

async fn stand_in() -> (String, Arc<Stand>) {
    let s = Arc::new(Stand::default());
    let app = Router::new()
        .route("/api/v5/plan", get(plan))
        .route("/", axum::routing::post(ntfy))
        .with_state(Arc::clone(&s));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), s)
}

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

async fn at(pool: &sqlx::MySqlPool, lat: f64, lon: f64, taken: DateTime<Utc>) {
    sqlx::query(
        "REPLACE INTO last_position (user_id, lat, lon, taken_at, accuracy) VALUES (?, ?, ?, ?, 10)",
    )
    .bind(OWNER)
    .bind(lat)
    .bind(lon)
    .bind(taken.naive_utc())
    .execute(pool)
    .await
    .unwrap();
}

/// The loop's planning step at `now`, over the itinerary as it is then: how many ways
/// it planned.
async fn minute(app: &AppState, now: DateTime<Utc>) -> usize {
    let legs = travel::trips::itinerary(&app.pool, OWNER).await.unwrap();
    leave::plan_due(app, OWNER, now, &legs).await.unwrap()
}

#[tokio::test]
async fn the_way_to_the_station_is_planned_near_the_time_and_shown() {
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
    let (base, stand) = stand_in().await;
    let app = AppState::new(
        pool.clone(),
        Config {
            gmail: Some(gmail_link::gmail(OWNER)),
            transitous_base_url: base,
            ..app_config::config()
        },
        reqwest::Client::new(),
    );

    // The market square, five minutes ago; more than a day ahead is too early.
    let now = utc("2026-12-05T09:00:00Z");
    at(&pool, 49.0094, 8.4037, now - Duration::minutes(5)).await;
    assert_eq!(minute(&app, now).await, 0);

    // Two hours ahead: planned, and the leg carries it. Nothing was advised,
    // so the way aims at 10:20, ten minutes before the train: the S1.
    let now = utc("2026-12-06T08:30:00Z");
    at(&pool, 49.0094, 8.4037, now - Duration::minutes(5)).await;
    assert_eq!(minute(&app, now).await, 1);
    assert_eq!(stand.plans.load(Ordering::SeqCst), 1);
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    let l = legs[0].leave.as_ref().expect("the plan joins its leg");
    assert_eq!(l.at, utc("2026-12-06T10:04:00Z"));
    assert_eq!(l.ride.as_ref().unwrap().line, "S1");
    assert_eq!(l.by_car, Some(utc("2026-12-06T10:10:00Z")));
    assert_eq!(l.position_at, now - Duration::minutes(5));

    // Five minutes on, not asked again.
    let soon = now + Duration::minutes(5);
    assert_eq!(minute(&app, soon).await, 0);
    assert_eq!(stand.plans.load(Ordering::SeqCst), 1);

    // An hour on with no new fix: the position is stale, nothing is planned.
    let later = now + Duration::hours(1);
    assert_eq!(minute(&app, later).await, 0);

    // At the station: no plan, and none shown; Transitous is not asked.
    at(&pool, 48.9936, 8.4012, later).await;
    assert_eq!(minute(&app, later).await, 1);
    assert_eq!(stand.plans.load(Ordering::SeqCst), 1);
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(legs[0].leave, None);
}

#[tokio::test]
async fn the_owner_is_told_to_leave_once_at_the_planned_time() {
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
    let (base, stand) = stand_in().await;
    let app = AppState::new(
        pool.clone(),
        Config {
            gmail: Some(gmail_link::gmail(OWNER)),
            transitous_base_url: base.clone(),
            ..app_config::config()
        },
        reqwest::Client::new(),
    );
    let to = travel::alerts::Ntfy {
        http: &app.http,
        base: &base,
        token: "tk_test",
    };
    let now = utc("2026-12-06T08:30:00Z");
    at(&pool, 49.0094, 8.4037, now).await;
    minute(&app, now).await;

    // Leave at 10:04: nothing at 10:01, told at 10:02, not again at 10:03.
    for (t, n) in [("10:01", 0), ("10:02", 1), ("10:03", 0)] {
        let when = utc(&format!("2026-12-06T{t}:00Z"));
        let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
        let told = leave::tell_due(&app, &to, OWNER, when, &legs).await;
        assert_eq!(told.unwrap(), n, "{t}");
    }
    assert_eq!(*stand.told.lock().unwrap(), ["Time to leave for RE 9999"]);

    // The history says what was planned, and what was told by it.
    let planned = history_rows::history(&pool, OWNER, "leave").await;
    assert_eq!(planned.len(), 1);
    assert_eq!(planned[0].1["plan"]["at"], "2026-12-06T10:04:00Z");
    let told = history_rows::history(&pool, OWNER, "alert").await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1["alert"]["title"], "Time to leave for RE 9999");
}

#[tokio::test]
async fn a_station_placed_once_places_every_ticket_that_names_it() {
    let (pool, _guard) = common::setup(OWNER).await;
    // DB's ticket gives no coordinates.
    let unplaced = BOOKED.replace(
        ",\n      \"geo\": {\"latitude\": 48.9935, \"longitude\": 8.4011}",
        "",
    );
    assert_ne!(unplaced, BOOKED);
    sqlx::query(
        "INSERT INTO source_message (user_id, gmail_id, received_at, sender, subject, raw, \
         extracted, extractor_version, extracted_at) VALUES (?, 'g1', ?, 's', 's', 'raw', ?, 'v', ?)",
    )
    .bind(OWNER)
    .bind(Utc::now().naive_utc())
    .bind(&unplaced)
    .bind(Utc::now().naive_utc())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM station_geo WHERE name = 'Karlsruhe Hbf'")
        .execute(&pool)
        .await
        .unwrap();
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(legs[0].from.as_ref().unwrap().geo, None);

    // A station of the same name in another country is another station.
    let elsewhere = travel::itinerary::Place {
        name: "Karlsruhe Hbf".into(),
        town: None,
        country: Some("ZZ".into()),
        geo: None,
    };
    travel::station_geo::remember(
        &pool,
        &elsewhere,
        travel::itinerary::Geo { lat: 1.0, lon: 1.0 },
    )
    .await
    .unwrap();
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(legs[0].from.as_ref().unwrap().geo, None);

    let here = legs[0].from.clone().unwrap();
    travel::station_geo::remember(
        &pool,
        &here,
        travel::itinerary::Geo {
            lat: 48.9935,
            lon: 8.4022,
        },
    )
    .await
    .unwrap();
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(
        legs[0].from.as_ref().unwrap().geo,
        Some(travel::itinerary::Geo {
            lat: 48.9935,
            lon: 8.4022
        })
    );
}

#[tokio::test]
async fn the_itinerary_says_the_owner_is_at_the_station() {
    let (pool, _guard) = common::setup(OWNER).await;
    // Two trains from there: one in an hour, one next week.
    for (gmail_id, ahead) in [("g1", Duration::hours(1)), ("g2", Duration::days(7))] {
        let leaves = (Utc::now() + ahead).to_rfc3339();
        sqlx::query(
            "INSERT INTO source_message (user_id, gmail_id, received_at, sender, subject, raw, \
             extracted, extractor_version, extracted_at) VALUES (?, ?, ?, 's', 's', 'raw', ?, 'v', ?)",
        )
        .bind(OWNER)
        .bind(gmail_id)
        .bind(Utc::now().naive_utc())
        .bind(BOOKED.replace("2026-12-06T11:30:00+01:00", &leaves))
        .bind(Utc::now().naive_utc())
        .execute(&pool)
        .await
        .unwrap();
    }
    let taken = Utc::now() - Duration::minutes(1);
    let here = || async {
        let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
        let until = |i: usize| legs[i].here_until.map(|t| t.timestamp());
        [until(0), until(1)]
    };
    at(&pool, 49.0094, 8.4037, taken).await;
    assert_eq!(
        here().await,
        [None; 2],
        "the market square is not the station"
    );

    at(&pool, 48.9936, 8.4012, taken).await;
    let until = (taken + travel::leave::FRESH_NEAR).timestamp();
    assert_eq!(
        here().await,
        [Some(until), None],
        "there for the train in an hour, half an hour from the fix; not for next week's"
    );
}
