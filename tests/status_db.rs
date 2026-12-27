//! The status poller against a stand-in Transitous: a booked train found,
//! followed, stored, and shown with the itinerary; a failed look-up keeps the
//! last status. Needs the gate's MariaDB.

mod app_config;
mod common;
mod gmail_link;
mod history_rows;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::{DateTime, Utc};
use travel::config::Config;
use travel::state::AppState;
use travel::status::poll;

const OWNER: &str = "status-owner";
const STOPTIMES: &str = include_str!("fixtures/transitous/stoptimes.json");
const TRIP: &str = include_str!("fixtures/transitous/trip.json");

#[derive(Default)]
struct Stand {
    finds: AtomicU32,
    follows: AtomicU32,
    down: AtomicBool,
    /// What was posted to the stand-in ntfy, as JSON.
    posted: std::sync::Mutex<Vec<serde_json::Value>>,
}

async fn ntfy(State(s): State<Arc<Stand>>, body: axum::Json<serde_json::Value>) -> Response {
    s.posted.lock().unwrap().push(body.0);
    StatusCode::OK.into_response()
}

fn answer(s: &Stand, body: &'static str) -> Response {
    if s.down.load(Ordering::SeqCst) {
        return (StatusCode::BAD_GATEWAY, "upstream down").into_response();
    }
    ([("content-type", "application/json")], body).into_response()
}

async fn stoptimes(State(s): State<Arc<Stand>>) -> Response {
    s.finds.fetch_add(1, Ordering::SeqCst);
    answer(&s, STOPTIMES)
}

async fn trip(State(s): State<Arc<Stand>>) -> Response {
    s.follows.fetch_add(1, Ordering::SeqCst);
    answer(&s, TRIP)
}

async fn stand_in() -> (String, Arc<Stand>) {
    let s = Arc::new(Stand::default());
    let app = Router::new()
        .route("/api/v5/stoptimes", get(stoptimes))
        .route("/api/v5/trip", get(trip))
        .route("/", axum::routing::post(ntfy))
        .with_state(Arc::clone(&s));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), s)
}

/// The booked train, as stored mail extracted it: Paris Est at 15:55 Paris time.
const BOOKED: &str = r#"[{"@type": "TrainReservation", "reservationNumber": "TESTAA",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "TGV INOUI 9999",
    "departureStation": {"@type": "TrainStation", "name": "Paris Est",
      "geo": {"latitude": 48.8768, "longitude": 2.3591}},
    "arrivalStation": {"@type": "TrainStation", "name": "Karlsruhe Hbf"},
    "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T15:55:00+01:00", "timezone": "Europe/Paris"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-07T18:34:00+01:00", "timezone": "Europe/Berlin"}}}]"#;

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

async fn mail(pool: &sqlx::MySqlPool, gmail_id: &str, received: DateTime<Utc>, extracted: &str) {
    sqlx::query(
        "INSERT INTO source_message (user_id, gmail_id, received_at, sender, subject, raw, \
         extracted, extractor_version, extracted_at) VALUES (?, ?, ?, 's', 's', 'raw', ?, 'v', ?)",
    )
    .bind(OWNER)
    .bind(gmail_id)
    .bind(received.naive_utc())
    .bind(extracted)
    .bind(received.naive_utc())
    .execute(pool)
    .await
    .unwrap();
}

/// travel with `base` for its Transitous and its ntfy.
fn app(pool: &sqlx::MySqlPool, base: String) -> AppState {
    let cfg = Config {
        gmail: Some(gmail_link::gmail(OWNER)),
        transitous_base_url: base.clone(),
        ntfy: Some(travel::config::NtfyConfig {
            url: base,
            token: "tk_test".into(),
            public_url: None,
        }),
        ..app_config::config()
    };
    AppState::new(pool.clone(), cfg, reqwest::Client::new())
}

/// The titles of what was posted.
fn titles(stand: &Stand) -> Vec<String> {
    let posted = stand.posted.lock().unwrap();
    let title = |p: &serde_json::Value| p["title"].as_str().unwrap().to_string();
    posted.iter().map(title).collect()
}

#[tokio::test]
async fn a_booked_train_is_found_followed_and_shown_and_a_failure_keeps_the_last_status() {
    let (pool, _guard) = common::setup(OWNER).await;
    mail(&pool, "g1", Utc::now(), BOOKED).await;
    let (base, stand) = stand_in().await;
    let app = app(&pool, base);
    let minute = |at: &str| poll::minute(&app, OWNER, utc(at));

    // An hour before departure: found once, then followed.
    minute("2030-03-07T14:00:00Z").await;
    assert_eq!(stand.finds.load(Ordering::SeqCst), 1);
    assert_eq!(stand.follows.load(Ordering::SeqCst), 1);

    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    let status = legs[0].status.as_ref().expect("the status joins its leg");
    assert_eq!(
        status.departure.as_ref().unwrap().expected,
        Some(utc("2030-03-07T15:40:00Z"))
    );
    assert_eq!(
        status.arrival.as_ref().unwrap().track.as_deref(),
        Some("10")
    );

    // The 45 minutes late it is running: told once, in the station's time.
    let posted = stand.posted.lock().unwrap().clone();
    assert_eq!(posted.len(), 1, "{posted:?}");
    assert_eq!(posted[0]["topic"], "travel");
    assert_eq!(posted[0]["title"], "TGV INOUI 9999 is 45 min late");

    // A minute later nothing is due.
    minute("2030-03-07T14:01:00Z").await;
    assert_eq!(stand.follows.load(Ordering::SeqCst), 1);

    // Two minutes on, the run is known: followed without a new search, and a
    // failure keeps what was read before and says why.
    stand.down.store(true, Ordering::SeqCst);
    minute("2030-03-07T14:02:00Z").await;
    assert_eq!(stand.finds.load(Ordering::SeqCst), 1);
    assert_eq!(stand.follows.load(Ordering::SeqCst), 2);
    let kept = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert_eq!(kept[0].status.as_ref(), Some(status));
    let error: Option<String> =
        sqlx::query_scalar("SELECT error FROM leg_status WHERE user_id = ?")
            .bind(OWNER)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(error.unwrap().contains("502"));

    // Up again and still 45 minutes late: nothing new to tell.
    stand.down.store(false, Ordering::SeqCst);
    minute("2030-03-07T14:04:00Z").await;
    assert_eq!(stand.posted.lock().unwrap().len(), 1);

    // The history has all three look-ups, the failed one too, and the one
    // message.
    let looked = history_rows::history(&pool, OWNER, "status").await;
    let late: Vec<_> = looked
        .iter()
        .map(|(_, e)| e["status"]["departure"]["expected"].as_str())
        .collect();
    let at = Some("2030-03-07T15:40:00Z");
    assert_eq!(late, [at, None, at]);
    assert!(looked[1].1["error"].as_str().unwrap().contains("502"));
    let told = history_rows::history(&pool, OWNER, "alert").await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1["alert"]["title"], "TGV INOUI 9999 is 45 min late");
    assert_eq!(told[0].0, looked[0].0, "the same leg");
}

/// On from Karlsruhe at 19:10: in time for the TGV as booked, thirty-six
/// minutes before; not for one an hour late.
const ONWARD: &str = r#"[{"@type": "TrainReservation", "reservationNumber": "TESTBB",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "RE 8888",
    "departureStation": {"@type": "TrainStation", "name": "Karlsruhe Hbf"},
    "arrivalStation": {"@type": "TrainStation", "name": "Offenburg"},
    "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T19:10:00+01:00", "timezone": "Europe/Berlin"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-07T19:50:00+01:00", "timezone": "Europe/Berlin"}}}]"#;

#[tokio::test]
async fn a_delay_that_breaks_the_change_is_told_with_it_and_once() {
    let (pool, _guard) = common::setup(OWNER).await;
    mail(&pool, "g1", Utc::now(), BOOKED).await;
    mail(&pool, "g2", Utc::now(), ONWARD).await;
    let (base, stand) = stand_in().await;
    let app = app(&pool, base);

    // Before it leaves, the same minute the delay is read: both are news.
    poll::minute(&app, OWNER, utc("2030-03-07T14:00:00Z")).await;
    let both = [
        "You’ll probably miss RE 8888",
        "TGV INOUI 9999 is 45 min late",
    ];
    assert_eq!(titles(&stand), both);
    let body = stand.posted.lock().unwrap()[0]["message"].clone();
    assert_eq!(
        body,
        "TGV INOUI 9999 is 1 h 00 late, in at Karlsruhe Hbf at 19:34. RE 8888 leaves at 19:10."
    );
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    assert!(legs[1].change.unwrap().missed);

    // Told, and nothing has changed since.
    poll::minute(&app, OWNER, utc("2030-03-07T14:02:00Z")).await;
    assert_eq!(titles(&stand), both);
}

/// Eurostar's email about the same train: leaving 25 minutes late.
const DELAYED: &str = r#"[{"@type": "TrainReservation", "reservationNumber": "TESTES",
  "x-travel-advice": true,
  "x-travel-status": {"source": "Eurostar email",
    "departs": {"@type": "QDateTime", "@value": "2030-03-07T11:56:00+00:00", "timezone": "Europe/London"},
    "arrives": {"@type": "QDateTime", "@value": "2030-03-07T15:16:00+01:00", "timezone": "Europe/Paris"}},
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "Eurostar 9998", "departureDay": "2030-03-07",
    "departureStation": {"@type": "TrainStation", "name": "London St Pancras Int'l"},
    "arrivalStation": {"@type": "TrainStation", "name": "Paris Gare du Nord"}}}]"#;

const EUROSTAR: &str = r#"[{"@type": "TrainReservation", "reservationNumber": "TESTES",
  "reservationFor": {"@type": "TrainTrip", "trainNumber": "Eurostar 9998",
    "departureStation": {"@type": "TrainStation", "name": "London St Pancras Int'l",
      "geo": {"latitude": 51.53, "longitude": -0.12528}},
    "arrivalStation": {"@type": "TrainStation", "name": "Paris Gare du Nord"},
    "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T11:31:00+00:00", "timezone": "Europe/London"},
    "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-07T14:51:00+01:00", "timezone": "Europe/Paris"}}}]"#;

/// A stand-in that knows Eurostar's timetable, as Transitous does, and no more.
async fn timetable_only() -> (String, Arc<Stand>) {
    const LISTED: &str = include_str!("fixtures/transitous/eurostar_stoptimes.json");
    const RUN: &str = include_str!("fixtures/transitous/eurostar_trip.json");
    let s = Arc::new(Stand::default());
    let json = |body: &'static str| ([("content-type", "application/json")], body);
    let app = Router::new()
        .route(
            "/api/v5/stoptimes",
            get(move || async move { json(LISTED) }),
        )
        .route("/api/v5/trip", get(move || async move { json(RUN) }))
        .route("/", axum::routing::post(ntfy))
        .with_state(Arc::clone(&s));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), s)
}

#[tokio::test]
async fn an_operators_email_is_told_and_no_timetable_silences_it() {
    let (pool, _guard) = common::setup(OWNER).await;
    mail(&pool, "g1", utc("2030-02-01T09:00:00Z"), EUROSTAR).await;
    let (base, stand) = timetable_only().await;
    let app = app(&pool, base);
    poll::minute(&app, OWNER, utc("2030-03-07T10:00:00Z")).await;
    assert_eq!(titles(&stand), [""; 0], "a timetable is not news");

    mail(&pool, "g2", utc("2030-03-07T10:20:00Z"), DELAYED).await;
    poll::minute(&app, OWNER, utc("2030-03-07T10:21:00Z")).await;
    assert_eq!(titles(&stand), ["Eurostar 9998 is 25 min late"]);

    // Looked up again since: the delay stands, on the screen and as told.
    poll::minute(&app, OWNER, utc("2030-03-07T10:24:00Z")).await;
    assert_eq!(titles(&stand).len(), 1);
    let legs = travel::trips::itinerary(&pool, OWNER).await.unwrap();
    let status = legs[0].status.as_ref().unwrap();
    assert_eq!(status.source, "Eurostar email");
    let leaves = status.departure.as_ref().unwrap();
    assert_eq!(leaves.expected, Some(utc("2030-03-07T11:56:00Z")));
}
