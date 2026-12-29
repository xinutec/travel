//! The commute, planned by the minute loop against stand-ins for TfL and
//! health: to work from home on a weekday morning, home from work in the
//! evening, each with the walk health measured and its own station found
//! once a day; between the two, or at the weekend, none. When the way is in
//! trouble the owner is told, by a stand-in for ntfy. Needs the gate's MariaDB.

mod app_config;
mod common;
mod history_rows;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use chrono::{DateTime, Utc};
use health_api::v1::{JOURNEYS, Journeys, Spread};
use travel::commute::{Bound, Phase, WalkSource, plan_due, shown};
use travel::config::{Config, HealthConfig, NtfyConfig};
use travel::position::{self, Position};
use travel::saved::{Role, SavedPlace};
use travel::state::AppState;

const OWNER: &str = "commute-owner";
const FROM_HOME: &str = include_str!("fixtures/tfl/journey.json");
const FROM_STATION: &str = include_str!("fixtures/tfl/from_station.json");
const ARRIVALS: &str = include_str!("fixtures/tfl/arrivals.json");
const STATUS: &str = include_str!("fixtures/tfl/status_all.json");
const MET_ORDER: &str = include_str!("fixtures/tfl/sequence_metropolitan.json");
/// An evening when the line there was in trouble: its rides, and the lines.
const DISRUPTED: &str = include_str!("fixtures/tfl/disrupted.json");
const DISRUPTED_STATUS: &str = include_str!("fixtures/tfl/status_christmas_eve.json");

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
    let seen = async |place: (f64, f64), taken: DateTime<Utc>| {
        let fix = fix(place, taken);
        position::store(&pool, OWNER, fix).await.unwrap();
    };
    let home = (HOME.lat, HOME.lon);
    seen(home, now - chrono::Duration::minutes(1)).await;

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

    // Out of the door, 350 m in two minutes: on the way, still planned.
    seen((HOME.lat - 0.00315, HOME.lon), later).await;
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
    seen(WORK, evening).await;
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
    seen(WORK, morning).await;
    assert_eq!(plan_due(&app, OWNER, morning).await.unwrap(), None);

    // Saturday at home: none either.
    let saturday = utc("2026-12-12T09:00:00Z");
    seen(home, saturday).await;
    assert_eq!(plan_due(&app, OWNER, saturday).await.unwrap(), None);
}

/// Finchley Road station, where the recorded answers board.
const STATION: (f64, f64) = (51.547264, -0.180448);
const WORK: (f64, f64) = (51.5308, -0.1238);
/// An office ten minutes' walk from the station.
const OFFICE: (f64, f64) = (51.5400, -0.180448);
/// A minute down the line.
const DOWN_THE_LINE: (f64, f64) = (51.5520, -0.1900);
/// Home for the way home: far from the station, so being at it is not home.
const FAR_HOME: (f64, f64) = (51.5800, -0.2800);

fn fix((lat, lon): (f64, f64), taken: DateTime<Utc>) -> Position {
    Position {
        at: travel::itinerary::Geo { lat, lon },
        taken,
        accuracy_m: Some(8.0),
    }
}

/// Minute by minute, as the loop does it: a step skipped here would hide a
/// rule that never fires there, as each minute plans anew.
#[tokio::test]
async fn the_way_home_is_followed_each_minute_to_the_train_and_home() {
    const WHO: &str = "commute-way-owner";
    let (pool, _guard) = common::setup(WHO).await;
    let (base, _asked) = stand_ins().await;
    let cfg = Config {
        tfl_base_url: base.clone(),
        health: Some(HealthConfig {
            url: base,
            token: "t".into(),
        }),
        ..app_config::config()
    };
    let app = AppState::new(pool.clone(), cfg, reqwest::Client::new());
    for (role, (lat, lon)) in [(Role::Home, FAR_HOME), (Role::Work, OFFICE)] {
        let place = SavedPlace {
            label: "Example".into(),
            lat,
            lon,
        };
        travel::saved::set(&pool, WHO, role, &place).await.unwrap();
    }
    // One minute after half past two: the phone's fix, if it has one, and
    // what the card then shows.
    let minute = async |m: i64, at: Option<(f64, f64)>| {
        let now = utc("2026-12-07T14:30:00Z") + chrono::Duration::minutes(m);
        if let Some(at) = at {
            position::store(&pool, WHO, fix(at, now)).await.unwrap();
        }
        plan_due(&app, WHO, now).await.unwrap();
        let shown = shown(&pool, WHO, now).await.unwrap();
        shown.map(|c| (c.phase, c.catches))
    };

    // From 14:33 a ten-minute walk: at work until 100 m off, on the way until
    // 300 m from the station.
    let mut phases = Vec::new();
    for walked in 0..=10 {
        let share = walked as f64 / 10.0;
        let at = |from: f64, to: f64| from + (to - from) * share;
        let place = (at(OFFICE.0, STATION.0), at(OFFICE.1, STATION.1));
        phases.push(minute(3 + walked, Some(place)).await.unwrap().0);
    }
    let (start, way, station) = (Phase::Start, Phase::Way, Phase::Station);
    assert_eq!(phases[..2], [start; 2]);
    assert_eq!(phases[2..7], [way; 5]);
    assert_eq!(phases[7..], [station; 4]);

    // On the platform the 14:47:26 is the one to catch until it is in.
    for m in 14..=17 {
        let (phase, catches) = minute(m, Some(STATION)).await.unwrap();
        assert_eq!(phase, Phase::Station);
        assert_eq!(catches[0].departs, utc("2026-12-07T14:47:26Z"), "14:{m}+30");
    }

    // Gone with it: aboard, there as long after as that ride takes (11 min).
    let (phase, on) = minute(18, Some(DOWN_THE_LINE)).await.unwrap();
    assert_eq!(phase, Phase::Aboard);
    assert_eq!(on.len(), 1);
    let off = on[0].arrives - utc("2026-12-07T14:58:26Z");
    assert!(off.num_seconds().abs() <= 60, "{off}");
    // The tunnel: no fix, and the card keeps that train.
    for m in 19..=22 {
        assert_eq!(minute(m, None).await, Some((Phase::Aboard, on.clone())));
    }
    // Seen at home: over, and no more is said.
    assert_eq!(minute(32, Some(FAR_HOME)).await, None);
    assert_eq!(minute(33, Some(FAR_HOME)).await, None);

    // The history has every minute of it, and nothing once it is over.
    let steps = history_rows::history(&pool, WHO, "commute").await;
    assert!(steps.iter().all(|(way, _)| way == "home"));
    let mut told: Vec<_> = steps
        .iter()
        .map(|(_, e)| e["outcome"]["planned"]["phase"].as_str())
        .collect();
    assert_eq!(told.len(), 21);
    told.dedup();
    let phases = ["start", "way", "station", "aboard"].map(Some);
    assert_eq!(told[..4], phases);
    assert_eq!(steps[20].1["outcome"], "over");
    // Where the owner was seen, by distance and never by coordinate.
    assert_eq!(steps[0].1["here"]["at_start"], true);
    let to_station = steps[14].1["here"]["to_station_m"].as_f64().unwrap();
    assert!(to_station < 20.0, "{to_station}");
    assert!(steps[15].1["here"]["riding"].is_string());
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
    position::store(&pool, WHO, fix(WORK, t)).await.unwrap();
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

/// ntfy's stand-in: what was posted, and how many posts to refuse first.
#[derive(Default)]
struct Posts {
    refuse: AtomicUsize,
    got: Mutex<Vec<serde_json::Value>>,
}

async fn posted(
    State(posts): State<Arc<Posts>>,
    axum::Json(message): axum::Json<serde_json::Value>,
) -> axum::http::StatusCode {
    let refused = |n: usize| n.checked_sub(1);
    let order = Ordering::SeqCst;
    if posts.refuse.fetch_update(order, order, refused).is_ok() {
        return axum::http::StatusCode::BAD_GATEWAY;
    }
    posts.got.lock().unwrap().push(message);
    axum::http::StatusCode::OK
}

/// An app for `who`, between `ends`, on the day of the recorded trouble: its
/// rides moved to `hour`, the line suspended where they are, and an ntfy that
/// refuses the first `refuse` posts.
async fn in_trouble(
    pool: &sqlx::MySqlPool,
    who: &str,
    ends: [(Role, (f64, f64)); 2],
    hour: &str,
    refuse: usize,
) -> (AppState, Arc<Posts>) {
    let posts = Arc::new(Posts::default());
    posts.refuse.store(refuse, Ordering::SeqCst);
    let json = |body: String| {
        move || {
            let body = body.clone();
            async move { ([("content-type", "application/json")], body) }
        }
    };
    let rides = DISRUPTED.replace("2026-12-24T23:", &format!("2026-12-24T{hour}:"));
    let mut lines: serde_json::Value = serde_json::from_str(DISRUPTED_STATUS).unwrap();
    for line in lines.as_array_mut().unwrap() {
        if line["id"] == "jubilee" {
            line["lineStatuses"][0]["statusSeverity"] = 2.into();
            line["lineStatuses"][0]["statusSeverityDescription"] = "Suspended".into();
        }
    }
    let stand_in = Router::new()
        .route("/Journey/JourneyResults/{from}/to/{to}", get(json(rides)))
        .route("/StopPoint/{stop}/Arrivals", get(json("[]".into())))
        .route("/Line/{lines}/Status", get(json(lines.to_string())))
        .route("/", post(posted))
        .with_state(Arc::clone(&posts));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, stand_in).await.unwrap() });
    let cfg = Config {
        tfl_base_url: base.clone(),
        ntfy: Some(NtfyConfig {
            url: base,
            token: "t".into(),
            public_url: None,
        }),
        ..app_config::config()
    };
    for (role, (lat, lon)) in ends {
        let place = SavedPlace {
            label: "Example".into(),
            lat,
            lon,
        };
        travel::saved::set(pool, who, role, &place).await.unwrap();
    }
    let app = AppState::new(pool.clone(), cfg, reqwest::Client::new());
    (app, posts)
}

/// The evening of the recorded trouble, minute by minute from the station:
/// told once it has stood, again after a post that failed, and then no more.
#[tokio::test]
async fn trouble_on_the_way_is_posted_once_and_kept_as_told() {
    const WHO: &str = "commute-warned-owner";
    let (pool, _guard) = common::setup(WHO).await;
    let ends = [(Role::Home, FAR_HOME), (Role::Work, OFFICE)];
    let (app, posts) = in_trouble(&pool, WHO, ends, "23", 1).await;
    // Ten minutes from the office to the station, then waiting there.
    let mut told_at = Vec::new();
    for m in 0..15 {
        let now = utc("2026-12-24T23:20:00Z") + chrono::Duration::minutes(m);
        let share = (m as f64 / 10.0).min(1.0);
        let at = (
            OFFICE.0 + (STATION.0 - OFFICE.0) * share,
            OFFICE.1 + (STATION.1 - OFFICE.1) * share,
        );
        position::store(&pool, WHO, fix(at, now)).await.unwrap();
        plan_due(&app, WHO, now).await.unwrap();
        let sent = posts.got.lock().unwrap().len();
        if sent > told_at.len() {
            told_at.push((m, shown(&pool, WHO, now).await.unwrap().unwrap().phase));
        }
    }
    // Wrong from the first minute, so due at the third; that post is refused.
    assert_eq!(told_at, [(4, Phase::Way)]);
    let sent = posts.got.lock().unwrap()[0].clone();
    assert_eq!(sent["title"], "Jubilee: suspended");
    let history = history_rows::history(&pool, WHO, "alert").await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].0, "home");
    assert_eq!(history[0].1["alert"]["title"], "Jubilee: suspended");
}

/// The same trouble early in the morning. At night the phone reports once an
/// hour, and that is no leaving: the message waits for half past seven.
#[tokio::test]
async fn trouble_before_the_morning_wakes_nobody_whose_phone_is_silent() {
    const WHO: &str = "commute-asleep-owner";
    let (pool, _guard) = common::setup(WHO).await;
    // The two places the other way round: home is near the station.
    let ends = [(Role::Home, OFFICE), (Role::Work, FAR_HOME)];
    let (app, posts) = in_trouble(&pool, WHO, ends, "07", 0).await;
    let mut told_at = Vec::new();
    let mut phases = Vec::new();
    for m in 0..=155 {
        let now = utc("2026-12-24T05:00:00Z") + chrono::Duration::minutes(m);
        if m % 62 == 0 {
            position::store(&pool, WHO, fix(OFFICE, now)).await.unwrap();
        }
        plan_due(&app, WHO, now).await.unwrap();
        phases.push(shown(&pool, WHO, now).await.unwrap().unwrap().phase);
        let sent = posts.got.lock().unwrap().len();
        if sent > told_at.len() {
            told_at.push(now.format("%H:%M").to_string());
        }
    }
    phases.dedup();
    assert_eq!(
        (phases, told_at),
        (vec![Phase::Start], vec!["07:30".into()])
    );
}
