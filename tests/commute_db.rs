//! The commute, planned by the minute loop against stand-ins for TfL and
//! health: to work from home on a weekday morning, home from work in the
//! evening, each with the walk health measured and its own station found
//! once a day; between the two, or at the weekend, none. Needs the gate's
//! MariaDB.

mod app_config;
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::extract::{Path, State};
use axum::routing::get;
use chrono::{DateTime, Utc};
use health_api::v1::{JOURNEYS, Journeys, Spread};
use travel::commute::{Bound, WalkSource, plan_due_with, shown};
use travel::config::{Config, HealthConfig};
use travel::leave::{Position, store_position};
use travel::saved::{Role, SavedPlace};
use travel::state::AppState;

const OWNER: &str = "commute-owner";
const FROM_HOME: &str = include_str!("fixtures/tfl/journey.json");
const FROM_STATION: &str = include_str!("fixtures/tfl/from_station.json");
const ARRIVALS: &str = include_str!("fixtures/tfl/arrivals.json");
const STATUS: &str = include_str!("fixtures/tfl/status_all.json");

const HOME: SavedPlace = SavedPlace {
    label: String::new(),
    lat: 51.5472,
    lon: -0.1810,
};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// How often the planner was asked from a place (a point) and from a station.
#[derive(Default)]
struct Asked {
    from_place: AtomicUsize,
    from_station: AtomicUsize,
}

async fn journey(
    State(asked): State<Arc<Asked>>,
    Path((from, _to)): Path<(String, String)>,
) -> ([(&'static str, &'static str); 1], &'static str) {
    let json = [("content-type", "application/json")];
    if from.contains(',') {
        asked.from_place.fetch_add(1, Ordering::SeqCst);
        (json, FROM_HOME)
    } else {
        asked.from_station.fetch_add(1, Ordering::SeqCst);
        (json, FROM_STATION)
    }
}

async fn health_journeys() -> axum::Json<Journeys> {
    let spread = |m: f64, p80: f64| Spread {
        n: 59,
        median_min: m,
        p80_min: p80,
        p90_min: p80 + 1.0,
    };
    axum::Json(Journeys {
        from_known: true,
        to_known: true,
        days: 180,
        n: 59,
        access: Some(spread(13.0, 16.0)),
        walking: Some(spread(12.0, 14.0)),
        by_first_line: Vec::new(),
    })
}

async fn stand_ins() -> (String, Arc<Asked>) {
    let asked = Arc::new(Asked::default());
    let json =
        |body: &'static str| move || async move { ([("content-type", "application/json")], body) };
    let app = Router::new()
        .route("/Journey/JourneyResults/{from}/to/{to}", get(journey))
        .route("/StopPoint/{stop}/Arrivals", get(json(ARRIVALS)))
        .route("/Line/{lines}/Status", get(json(STATUS)))
        .route(JOURNEYS, get(health_journeys))
        .with_state(Arc::clone(&asked));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, asked)
}

#[tokio::test]
async fn each_way_is_planned_from_where_it_starts_in_its_hours() {
    let (pool, _guard) = common::setup(OWNER).await;
    let (base, asked) = stand_ins().await;
    let app = AppState::new(
        pool.clone(),
        Config {
            tfl_base_url: base.clone(),
            health: Some(HealthConfig {
                url: base,
                token: "t".into(),
            }),
            ..app_config::config()
        },
        reqwest::Client::new(),
    );
    for (role, place) in [
        (Role::Home, HOME),
        (
            Role::Work,
            SavedPlace {
                lat: 51.5308,
                lon: -0.1238,
                ..HOME
            },
        ),
    ] {
        let place = SavedPlace {
            label: "Example".into(),
            ..place
        };
        travel::saved::set(&pool, OWNER, role, &place)
            .await
            .unwrap();
    }
    // Monday, 13:30 in London (December: UTC). At home, a fix a minute old.
    let now = utc("2026-12-07T13:30:00Z");
    let at = |lat: f64, lon: f64, taken: DateTime<Utc>| Position {
        at: travel::itinerary::Geo { lat, lon },
        taken,
    };
    store_position(
        &pool,
        OWNER,
        at(HOME.lat, HOME.lon, now - chrono::Duration::minutes(1)),
        Some(8.0),
    )
    .await
    .unwrap();

    assert_eq!(
        plan_due_with(&app, OWNER, now).await.unwrap(),
        Some(Bound::Work)
    );
    let m = shown(&pool, OWNER, now)
        .await
        .unwrap()
        .expect("planned and shown");
    assert_eq!(
        (m.bound, m.station.as_str()),
        (Bound::Work, "Finchley Road")
    );
    // The owner's own walk, from health.
    assert_eq!((m.walk.source, m.walk.p80_min), (WalkSource::Health, 14.0));
    assert_eq!(m.catches.len(), 3);
    // Leaving is never sooner than five minutes from now.
    assert!(
        m.catches
            .iter()
            .all(|c| c.leave_by >= now + chrono::Duration::minutes(5))
    );
    assert!(
        m.catches
            .iter()
            .all(|c| c.departs >= now + chrono::Duration::minutes(5 + 14))
    );
    assert_eq!(m.troubles.len(), 3);

    // A minute later the day's station is kept: the planner is asked only
    // from the station.
    let later = now + chrono::Duration::minutes(1);
    assert_eq!(
        plan_due_with(&app, OWNER, later).await.unwrap(),
        Some(Bound::Work)
    );
    assert_eq!(asked.from_place.load(Ordering::SeqCst), 1);
    assert_eq!(asked.from_station.load(Ordering::SeqCst), 2);

    // Out of the door: no plan, and none shown.
    let away = at(51.52, -0.15, later);
    store_position(&pool, OWNER, away, Some(8.0)).await.unwrap();
    assert_eq!(plan_due_with(&app, OWNER, later).await.unwrap(), None);
    assert_eq!(shown(&pool, OWNER, later).await.unwrap(), None);

    // At work that evening: the way home, from its own station lookup.
    let evening = utc("2026-12-07T19:20:00Z");
    store_position(&pool, OWNER, at(51.5308, -0.1238, evening), Some(8.0))
        .await
        .unwrap();
    assert_eq!(
        plan_due_with(&app, OWNER, evening).await.unwrap(),
        Some(Bound::Home)
    );
    let e = shown(&pool, OWNER, evening)
        .await
        .unwrap()
        .expect("the way home");
    assert_eq!(e.bound, Bound::Home);
    assert_eq!(asked.from_place.load(Ordering::SeqCst), 2);

    // At work in the morning: neither way.
    let morning = utc("2026-12-08T09:30:00Z");
    store_position(&pool, OWNER, at(51.5308, -0.1238, morning), Some(8.0))
        .await
        .unwrap();
    assert_eq!(plan_due_with(&app, OWNER, morning).await.unwrap(), None);

    // Saturday at home: none either.
    let saturday = utc("2026-12-12T09:00:00Z");
    store_position(&pool, OWNER, at(HOME.lat, HOME.lon, saturday), Some(8.0))
        .await
        .unwrap();
    assert_eq!(plan_due_with(&app, OWNER, saturday).await.unwrap(), None);
}
