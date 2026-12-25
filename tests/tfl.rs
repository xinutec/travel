//! TfL's answers, as recorded at Finchley Road (Metropolitan and Jubilee) on a
//! December afternoon: routes by their first ride, live departures soonest
//! first, and only the lines not on Good Service.

use chrono::{DateTime, Utc};
use serde_json::Value;
use travel::tfl::{arrivals, routes, stop_order, troubles, unpointed};

fn fixture(name: &str) -> Value {
    let text = std::fs::read_to_string(format!("tests/fixtures/tfl/{name}")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

#[test]
fn a_route_is_its_first_ride_in_london_time_read_as_utc() {
    let r = routes(&fixture("from_station.json"));
    assert_eq!(r.len(), 3);
    let first = &r[0];
    assert_eq!(first.first.line, "metropolitan");
    assert_eq!(first.first.line_name, "Metropolitan");
    assert_eq!(first.first.direction, "outbound");
    assert_eq!(first.first.stop, "940GZZLUFYR");
    assert_eq!(first.first.stop_name, "Finchley Road");
    assert_eq!(first.first.alights, "940GZZLUKSX");
    let at = first.first.at.expect("the station's position");
    assert!((at.lat - 51.5473).abs() < 0.001 && (at.lon + 0.1804).abs() < 0.001);
    // December: London is on UTC.
    assert_eq!(first.first.departs, utc("2026-12-07T14:47:00Z"));
    assert_eq!(first.arrives, utc("2026-12-07T14:58:00Z"));
    assert_eq!((first.changes, first.walk_before), (0, 0));
}

#[test]
fn the_walk_before_the_first_ride_is_the_planners() {
    let r = routes(&fixture("journey.json"));
    assert_eq!(r[0].first.line, "jubilee");
    assert_eq!(r[0].walk_before, 6);
}

#[test]
fn departures_come_soonest_first_with_their_direction() {
    let a = arrivals(&fixture("arrivals.json"));
    assert!(a.windows(2).all(|w| w[0].expected <= w[1].expected));
    assert!(
        a.iter().any(|x| x.line == "metropolitan"
            && x.direction == "outbound"
            && x.towards == "Aldgate")
    );
}

/// A board where some trains have no direction, as Wembley Park shows them.
fn undirected() -> Value {
    let train = |line: &str, dir: Option<&str>, platform: &str, towards: &str, at: &str| {
        serde_json::json!({
            "lineId": line, "direction": dir, "platformName": platform,
            "towards": towards, "expectedArrival": at,
        })
    };
    Value::Array(vec![
        train(
            "metropolitan",
            Some("outbound"),
            "Southbound - Platform 5",
            "Aldgate",
            "2026-12-11T11:45:48Z",
        ),
        train(
            "metropolitan",
            None,
            "Southbound - Platform 6",
            "Check Front of Train",
            "2026-12-11T11:40:48Z",
        ),
        train(
            "metropolitan",
            Some("inbound"),
            "Northbound - Platform 2",
            "Uxbridge",
            "2026-12-11T11:35:47Z",
        ),
        train(
            "jubilee",
            Some("outbound"),
            "Southbound - Platform 4",
            "Stratford",
            "2026-12-11T11:35:48Z",
        ),
        train(
            "hammersmith-city",
            None,
            "Southbound - Platform 5",
            "Check Front of Train",
            "2026-12-11T11:50:00Z",
        ),
        train(
            "metropolitan",
            None,
            "Westbound - Platform 9",
            "Check Front of Train",
            "2026-12-11T11:52:00Z",
        ),
    ])
}

#[test]
fn a_train_with_no_direction_goes_the_way_of_its_side() {
    let a = arrivals(&undirected());
    let at = |t: &str| a.iter().find(|x| x.expected == utc(t)).expect(t);
    // Southbound on the Met is outbound there; the unknown destination is blank.
    let met = at("2026-12-11T11:40:48Z");
    assert_eq!(
        (met.direction.as_str(), met.towards.as_str()),
        ("outbound", "")
    );
    // No Hammersmith & City train has a direction: another line's side tells.
    assert_eq!(at("2026-12-11T11:50:00Z").direction, "outbound");
    // A side no train names is not guessed.
    assert!(a.iter().all(|x| x.expected != utc("2026-12-11T11:52:00Z")));
}

#[test]
fn a_departure_says_where_it_ends_when_the_board_knows() {
    let a = arrivals(&fixture("arrivals.json"));
    let ends = |t: &str| {
        a.iter()
            .find(|x| x.expected == utc(t) && x.line == "metropolitan")
            .map(|x| x.destination.clone())
    };
    assert_eq!(
        ends("2026-12-07T15:09:55Z"),
        Some(Some("940GZZLUBST".into()))
    );
    assert_eq!(ends("2026-12-07T15:11:55Z"), Some(None));
}

// Stations by NaPTAN id: Finchley Road, Baker Street, King's Cross St.
// Pancras, Aldgate; Bond Street, North Greenwich on the Jubilee.
const FYR: &str = "940GZZLUFYR";
const BST: &str = "940GZZLUBST";
const KSX: &str = "940GZZLUKSX";
const ALD: &str = "940GZZLUALD";

#[test]
fn a_train_reaches_a_station_only_if_it_ends_there_or_beyond() {
    let met = stop_order(&fixture("sequence_metropolitan.json"));
    assert_eq!(met.0.len(), 4, "one order per branch");
    assert_eq!(met.reaches(FYR, KSX, ALD), Some(true));
    assert_eq!(met.reaches(FYR, KSX, KSX), Some(true));
    // Turned at Baker Street: short of King's Cross, but far enough for it.
    assert_eq!(met.reaches(FYR, KSX, BST), Some(false));
    assert_eq!(met.reaches(FYR, BST, BST), Some(true));
    // An end the line does not call at cannot be told.
    assert_eq!(met.reaches(FYR, KSX, "940GZZLUXXX"), None);
    let jub = stop_order(&fixture("sequence_jubilee.json"));
    assert_eq!(jub.reaches(FYR, "940GZZLUBND", "940GZZLUNGW"), Some(true));
}

#[test]
fn only_lines_not_running_as_they_should_are_troubles() {
    assert!(troubles(&fixture("status.json")).is_empty());
    let t = troubles(&fixture("status_all.json"));
    let lines: Vec<&str> = t.iter().map(|s| s.line.as_str()).collect();
    assert_eq!(lines, ["Central", "District", "Victoria"]);
    assert_eq!(t[0].status, "Minor Delays");
}

#[test]
fn a_trouble_is_serious_when_it_changes_plans() {
    // Christmas Eve, late: delays, part closures and lines already closed.
    let t = troubles(&fixture("status_christmas_eve.json"));
    let of = |id: &str| {
        let s = t.iter().find(|s| s.id == id).expect(id);
        (s.status.as_str(), s.serious())
    };
    assert_eq!(of("jubilee"), ("Minor Delays", false));
    assert_eq!(of("piccadilly"), ("Part Closure", true));
    assert_eq!(of("mildmay"), ("Service Closed", true));
}

#[test]
fn a_route_names_its_lines_in_trouble_where_it_rides_them() {
    let r = routes(&fixture("disrupted.json"));
    assert_eq!(r[0].disrupted, ["jubilee"]);
    // Trouble elsewhere on a line, or none: the ride is not marked.
    let r = routes(&fixture("from_station.json"));
    assert!(r.iter().all(|r| r.disrupted.is_empty()));
}

#[test]
fn a_logged_path_names_no_point() {
    assert_eq!(
        unpointed("/Journey/JourneyResults/51.5,-0.1/to/940GZZLUKSX"),
        "/Journey/JourneyResults/…/to/940GZZLUKSX"
    );
    assert_eq!(
        unpointed("/StopPoint/940GZZLUFYR/Arrivals"),
        "/StopPoint/940GZZLUFYR/Arrivals"
    );
    // Line ids joined by commas are not a point.
    assert_eq!(
        unpointed("/Line/metropolitan,jubilee/Status"),
        "/Line/metropolitan,jubilee/Status"
    );
}
