//! A change across town against a stand-in Transitous: too far to walk, it is
//! planned by public transport from the station the first train comes in at,
//! long before; shown with the minutes to spare; and its "time to leave" kept
//! for when the owner is off that train. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Query, State};
use axum::routing::{get, post};
use chrono::{DateTime, Duration, Utc};
use travel::alerts::Ntfy;
use travel::change::Change;
use travel::config::Config;
use travel::itinerary::Leg;
use travel::state::AppState;
use travel::status::{Call, Status};

const OWNER: &str = "across-owner";
const RIDES: &str = include_str!("fixtures/transitous/across_lyon_nord.json");
const WALK: &str = include_str!("fixtures/transitous/walk_lyon_nord.json");

/// A TGV into Paris Gare de Lyon at 13:30Z, then a Eurostar from Gare du Nord
/// at 17:02Z, which wants its passengers an hour before.
const BOOKED: &str = r#"[
 {"@type": "TrainReservation", "reservationNumber": "TESTX1",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "TGV INOUI 9999",
    "departureStation": {"@type": "TrainStation", "name": "Lyon Part Dieu"},
    "arrivalStation": {"@type": "TrainStation", "name": "Paris Gare de Lyon", "geo": {"latitude": 48.8443, "longitude": 2.3744}},
    "departureTime": {"@type": "QDateTime", "@value": "2026-12-29T12:30:00+01:00", "timezone": "Europe/Paris"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2026-12-29T14:30:00+01:00", "timezone": "Europe/Paris"}}},
 {"@type": "TrainReservation", "reservationNumber": "TESTX2",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "9998", "provider": {"@type": "Organization", "name": "Eurostar"},
    "departureStation": {"@type": "TrainStation", "name": "Paris Gare du Nord", "geo": {"latitude": 48.8809, "longitude": 2.3553}},
    "arrivalStation": {"@type": "TrainStation", "name": "London St Pancras"},
    "departureTime": {"@type": "QDateTime", "@value": "2026-12-29T18:02:00+01:00", "timezone": "Europe/Paris"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2026-12-29T19:30:00+00:00", "timezone": "Europe/London"}}}]"#;

#[derive(Default)]
struct Stand {
    asked: Mutex<Vec<HashMap<String, String>>>,
    told: Mutex<Vec<String>>,
}

async fn plan(
    State(s): State<Arc<Stand>>,
    Query(q): Query<HashMap<String, String>>,
) -> ([(&'static str, &'static str); 1], &'static str) {
    let on_foot = q.get("directModes").is_some_and(|m| m == "WALK");
    s.asked.lock().unwrap().push(q);
    let body = if on_foot { WALK } else { RIDES };
    ([("content-type", "application/json")], body)
}

async fn ntfy(State(s): State<Arc<Stand>>, body: axum::Json<serde_json::Value>) {
    let title = body.0["title"].as_str().unwrap_or_default().to_string();
    s.told.lock().unwrap().push(title);
}

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

async fn itinerary(app: &AppState) -> Vec<Leg> {
    travel::trips::itinerary(&app.pool, OWNER).await.unwrap()
}

/// The loop's planning at `now`: how many ways, and how many walks.
async fn minute(app: &AppState, now: DateTime<Utc>) -> (usize, usize) {
    let legs = itinerary(app).await;
    let ways = travel::leave::plan_due(app, OWNER, now, &legs).await;
    let walks = travel::walks::ensure(app, &legs).await;
    (ways.unwrap(), walks.unwrap())
}

/// The TGV looked up: in at `expected`.
async fn runs(app: &AppState, tgv: &Leg, expected: &str) {
    let status = Status {
        source: "Transitous".into(),
        checked_at: utc("2026-12-29T13:00:00Z"),
        departure: None,
        arrival: Some(Call {
            scheduled: utc("2026-12-29T13:30:00Z"),
            expected: Some(utc(expected)),
            track: None,
            scheduled_track: None,
            cancelled: false,
        }),
        cancelled: false,
        real_time: true,
    };
    sqlx::query(
        "REPLACE INTO leg_status (user_id, leg_key, status, checked_at) VALUES (?, ?, ?, ?)",
    )
    .bind(OWNER)
    .bind(tgv.key())
    .bind(serde_json::to_string(&status).unwrap())
    .bind(status.checked_at.naive_utc())
    .execute(&app.pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_change_across_town_goes_by_public_transport() {
    let (pool, _guard) = common::setup(OWNER).await;
    sqlx::query("DELETE FROM walk_route WHERE from_name = 'Paris Gare de Lyon'")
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
    let router = Router::new()
        .route("/api/v5/plan", get(plan))
        .route("/", post(ntfy))
        .with_state(Arc::clone(&stand));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let app = AppState::new(
        pool.clone(),
        Config {
            gmail: Some(gmail_link::gmail(OWNER)),
            transitous_base_url: base.clone(),
            ..app_config::config()
        },
        reqwest::Client::new(),
    );

    // Nine days ahead. Until the walk is known, nobody says it is too far.
    let now = utc("2026-12-20T09:00:00Z");
    assert_eq!(minute(&app, now).await, (0, 1));
    assert_eq!(itinerary(&app).await[1].change, None);
    assert_eq!(minute(&app, now + Duration::minutes(1)).await, (1, 0));
    // Daily from then on.
    assert_eq!(minute(&app, now + Duration::hours(23)).await, (0, 0));
    assert_eq!(minute(&app, now + Duration::hours(25)).await, (1, 0));

    // Asked from one station to the other, to be there an hour before.
    let asked = stand.asked.lock().unwrap()[1].clone();
    let q = |k: &str| asked.get(k).map(String::as_str);
    assert_eq!(q("fromPlace"), Some("48.8443,2.3744"));
    assert_eq!(q("toPlace"), Some("48.8809,2.3553"));
    assert_eq!(q("time"), Some("2026-12-29T16:02:00Z"));
    assert_eq!(q("arriveBy"), Some("true"));

    let legs = itinerary(&app).await;
    let on = &legs[1];
    assert_eq!(on.walk, None, "an hour on foot is no way to change trains");
    let way = on.leave.as_ref().expect("the ride across joins its leg");
    let ride = way.ride.as_ref().unwrap();
    assert_eq!(
        (ride.line.as_str(), ride.from.as_str()),
        ("RER D", "Gare de Lyon")
    );
    assert_eq!(way.at, utc("2026-12-29T15:42:00Z"));
    // Off the TGV at 13:35, and 15:42 is the last to set off.
    let change = |spare, missed| Some(Change { spare, missed });
    assert_eq!(on.change, change(127, false));
    assert_eq!(legs[0].change, None);

    // On board, and so late that the last way there will be missed.
    let to = Ntfy {
        http: &app.http,
        base: &base,
        token: "tk_test",
    };
    runs(&app, &legs[0], "2026-12-29T16:00:00Z").await;
    let legs = itinerary(&app).await;
    assert_eq!(legs[1].change, change(-23, false));
    // Nobody can set off from a train.
    let leave_time = utc("2026-12-29T15:41:00Z");
    let told = |legs| travel::leave::tell_due(&app, &to, OWNER, leave_time, legs);
    assert_eq!(told(&legs).await.unwrap(), 0);

    // On time instead, and off it: told when to go.
    runs(&app, &legs[0], "2026-12-29T13:30:00Z").await;
    assert_eq!(told(&itinerary(&app).await).await.unwrap(), 1);
    assert_eq!(
        *stand.told.lock().unwrap(),
        ["Time to leave for Eurostar 9998"]
    );
}
