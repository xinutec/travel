//! The commute, planned by the minute loop against stand-ins for TfL and
//! health: to work from home on a weekday morning, home from work in the
//! evening, each with the walk health measured and its own station found
//! once a day; between the two, or at the weekend, none. Needs the gate's
//! MariaDB.

mod app_config;
mod common;
mod history_rows;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::extract::{Path, State};
use axum::routing::get;
use chrono::{DateTime, Utc};
use health_api::v1::{JOURNEYS, Journeys, Spread};
use travel::commute::{Bound, Phase, WalkSource, plan_due, shown};
use travel::config::{Config, HealthConfig};
use travel::leave::{Position, store_position};
use travel::saved::{Role, SavedPlace};
use travel::state::AppState;

const OWNER: &str = "commute-owner";
const FROM_HOME: &str = include_str!("fixtures/tfl/journey.json");
const FROM_STATION: &str = include_str!("fixtures/tfl/from_station.json");
const ARRIVALS: &str = include_str!("fixtures/tfl/arrivals.json");
const STATUS: &str = include_str!("fixtures/tfl/status_all.json");
const MET_ORDER: &str = include_str!("fixtures/tfl/sequence_metropolitan.json");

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
    stop_order: AtomicUsize,
}

async fn stop_order(
    State(asked): State<Arc<Asked>>,
    Path((line, _direction)): Path<(String, String)>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    asked.stop_order.fetch_add(1, Ordering::SeqCst);
    match line.as_str() {
        "metropolitan" => ([("content-type", "application/json")], MET_ORDER).into_response(),
        _ => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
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
        .route("/Line/{line}/Route/Sequence/{direction}", get(stop_order))
        .route(JOURNEYS, get(health_journeys))
        // TfL with its planner up and all else down.
        .route(
            "/planner-only/Journey/JourneyResults/{from}/to/{to}",
            get(journey),
        )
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

    assert_eq!(plan_due(&app, OWNER, now).await.unwrap(), Some(Bound::Work));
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
    assert_eq!(m.troubles.map(|t| t.len()), Some(3));

    // A minute later the day's station is kept: the planner is asked only
    // from the station.
    let later = now + chrono::Duration::minutes(1);
    assert_eq!(
        plan_due(&app, OWNER, later).await.unwrap(),
        Some(Bound::Work)
    );
    assert_eq!(asked.from_place.load(Ordering::SeqCst), 1);
    assert_eq!(asked.from_station.load(Ordering::SeqCst), 2);
    // The Met's stop order is read once for the day.
    assert_eq!(asked.stop_order.load(Ordering::SeqCst), 1);

    // Out of the door: on the way, still planned.
    let away = at(51.52, -0.15, later);
    store_position(&pool, OWNER, away, Some(8.0)).await.unwrap();
    assert_eq!(
        plan_due(&app, OWNER, later).await.unwrap(),
        Some(Bound::Work)
    );
    assert_eq!(
        shown(&pool, OWNER, later).await.unwrap().map(|c| c.phase),
        Some(Phase::Way)
    );

    // Not planned again for longer than a commute goes on: over.
    let lapsed = later + chrono::Duration::minutes(20);
    assert_eq!(plan_due(&app, OWNER, lapsed).await.unwrap(), None);
    assert_eq!(shown(&pool, OWNER, lapsed).await.unwrap(), None);

    // At work that evening: the way home, from its own station lookup.
    let evening = utc("2026-12-07T19:20:00Z");
    store_position(&pool, OWNER, at(51.5308, -0.1238, evening), Some(8.0))
        .await
        .unwrap();
    assert_eq!(
        plan_due(&app, OWNER, evening).await.unwrap(),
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
    assert_eq!(plan_due(&app, OWNER, morning).await.unwrap(), None);

    // Saturday at home: none either.
    let saturday = utc("2026-12-12T09:00:00Z");
    store_position(&pool, OWNER, at(HOME.lat, HOME.lon, saturday), Some(8.0))
        .await
        .unwrap();
    assert_eq!(plan_due(&app, OWNER, saturday).await.unwrap(), None);
}

/// Finchley Road station, where the recorded answers board.
const STATION: (f64, f64) = (51.547264, -0.180448);
const WORK: (f64, f64) = (51.5308, -0.1238);
/// Home for the way home: far from the station, so being at it is not home.
const FAR_HOME: (f64, f64) = (51.5800, -0.2800);

#[tokio::test]
async fn the_way_home_follows_the_owner_from_work_to_the_train() {
    const WHO: &str = "commute-way-owner";
    let (pool, _guard) = common::setup(WHO).await;
    let (base, _asked) = stand_ins().await;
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
    for (role, (lat, lon)) in [(Role::Home, FAR_HOME), (Role::Work, WORK)] {
        let place = SavedPlace {
            label: "Example".into(),
            lat,
            lon,
        };
        travel::saved::set(&pool, WHO, role, &place).await.unwrap();
    }
    let fix = |(lat, lon): (f64, f64), taken: DateTime<Utc>| Position {
        at: travel::itinerary::Geo { lat, lon },
        taken,
    };
    let step = |now: &'static str| utc(now);
    let phase_at = |now: DateTime<Utc>| {
        let pool = pool.clone();
        async move {
            shown(&pool, WHO, now)
                .await
                .unwrap()
                .map(|c| (c.phase, c.catches))
        }
    };

    // At work, on a Monday afternoon: when to leave.
    let t = step("2026-12-07T14:30:00Z");
    store_position(&pool, WHO, fix(WORK, t), Some(8.0))
        .await
        .unwrap();
    assert_eq!(plan_due(&app, WHO, t).await.unwrap(), Some(Bound::Home));
    assert_eq!(phase_at(t).await.unwrap().0, Phase::Start);

    // A kilometre on: on the way.
    let t = step("2026-12-07T14:33:00Z");
    store_position(&pool, WHO, fix((51.5390, -0.1400), t), Some(8.0))
        .await
        .unwrap();
    plan_due(&app, WHO, t).await.unwrap();
    assert_eq!(phase_at(t).await.unwrap().0, Phase::Way);

    // At the station: the next trains, from its platform.
    let t = step("2026-12-07T14:40:00Z");
    store_position(&pool, WHO, fix(STATION, t), Some(8.0))
        .await
        .unwrap();
    plan_due(&app, WHO, t).await.unwrap();
    let (p, catches) = phase_at(t).await.unwrap();
    assert_eq!(p, Phase::Station);
    let first = catches.first().expect("a train to catch").clone();

    // Underground: no new fix. The train has gone, so aboard it, and the
    // card keeps that train.
    let t = first.departs + chrono::Duration::minutes(1);
    plan_due(&app, WHO, t).await.unwrap();
    let (p, catches) = phase_at(t).await.unwrap();
    assert_eq!(p, Phase::Aboard);
    assert_eq!(catches, std::slice::from_ref(&first));

    // Seen at home: over.
    let t = first.arrives + chrono::Duration::minutes(5);
    store_position(&pool, WHO, fix(FAR_HOME, t), Some(8.0))
        .await
        .unwrap();
    plan_due(&app, WHO, t).await.unwrap();
    assert_eq!(phase_at(t).await, None);

    // The history has every step of it, and nothing once it is over.
    plan_due(&app, WHO, t).await.unwrap();
    let steps = history_rows::history(&pool, WHO, "commute").await;
    assert!(steps.iter().all(|(way, _)| way == "home"));
    let phases: Vec<_> = steps
        .iter()
        .map(|(_, e)| e["outcome"]["planned"]["phase"].as_str())
        .collect();
    let on = ["start", "way", "station", "aboard"].map(Some);
    assert_eq!(phases[..4], on);
    assert_eq!(steps.len(), 5);
    assert_eq!(steps[4].1["outcome"], "over");
    // Where the owner was seen, by distance and never by coordinate.
    assert_eq!(steps[0].1["here"]["at_start"], true);
    let to_station = steps[2].1["here"]["to_station_m"].as_f64().unwrap();
    assert!(to_station < 20.0, "{to_station}");
    assert!(!steps.iter().any(|(_, e)| e.to_string().contains("51.5")));
}

#[tokio::test]
async fn tfl_partly_down_is_planned_by_timetable_and_wholly_down_leaves_the_last_plan() {
    const WHO: &str = "commute-down-owner";
    let (pool, _guard) = common::setup(WHO).await;
    let (base, _asked) = stand_ins().await;
    let app = |tfl_base_url: String| {
        let cfg = Config {
            tfl_base_url,
            ..app_config::config()
        };
        AppState::new(pool.clone(), cfg, reqwest::Client::new())
    };
    for (role, (lat, lon)) in [(Role::Home, FAR_HOME), (Role::Work, WORK)] {
        let place = SavedPlace {
            label: "Example".into(),
            lat,
            lon,
        };
        travel::saved::set(&pool, WHO, role, &place).await.unwrap();
    }
    let t = utc("2026-12-07T14:30:00Z");
    let (lat, lon) = WORK;
    let pos = Position {
        at: travel::itinerary::Geo { lat, lon },
        taken: t,
    };
    store_position(&pool, WHO, pos, Some(8.0)).await.unwrap();
    let up = app(base.clone());
    assert_eq!(plan_due(&up, WHO, t).await.unwrap(), Some(Bound::Home));
    let live = shown(&pool, WHO, t).await.unwrap().expect("planned");
    assert_eq!(live.troubles.map(|t| t.len()), Some(3));

    // No live board and no line status: the timetable, and the status is
    // said to be unknown, not good.
    let t = t + chrono::Duration::minutes(1);
    let partly = app(format!("{base}/planner-only"));
    assert_eq!(plan_due(&partly, WHO, t).await.unwrap(), Some(Bound::Home));
    let plan = shown(&pool, WHO, t).await.unwrap();
    let timetabled = plan.as_ref().expect("planned");
    assert!(!timetabled.catches.is_empty());
    assert!(timetabled.catches.iter().all(|c| !c.live));
    assert_eq!(timetabled.troubles, None);

    let down = app(format!("{base}/down"));
    let later = t + chrono::Duration::minutes(1);
    assert_eq!(plan_due(&down, WHO, later).await.unwrap(), None);
    assert_eq!(shown(&pool, WHO, later).await.unwrap(), plan);
    let steps = history_rows::history(&pool, WHO, "commute").await;
    assert_eq!(steps.len(), 3);
    let why = steps[2].1["outcome"]["failed"].as_str().unwrap();
    assert!(why.contains("404"), "{why}");
}
