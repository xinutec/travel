//! The commute's rules: when each way is due, and which trains to catch from
//! the platform, timed by the owner's own walk.

use chrono::{DateTime, Duration, Utc};
use travel::commute::{Bound, StationWalk, WalkSource, catches, due};
use travel::tfl::{arrivals, routes};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn fixture(name: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(format!("tests/fixtures/tfl/{name}")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn walk(p80: f64) -> StationWalk {
    StationWalk {
        median_min: p80 - 2.0,
        p80_min: p80,
        n: 59,
        source: WalkSource::Health,
    }
}

#[test]
fn to_work_is_a_weekday_morning_and_home_the_afternoon_and_evening() {
    // The 7th is a Monday, the 5th a Saturday.
    assert!(due(Bound::Work, utc("2026-12-07T08:00:00Z")));
    assert!(!due(Bound::Work, utc("2026-12-07T04:30:00Z")));
    assert!(!due(Bound::Work, utc("2026-12-07T14:30:00Z")));
    assert!(!due(Bound::Work, utc("2026-12-05T08:00:00Z")));
    // Summer: 04:30 UTC is 05:30 in London.
    assert!(due(Bound::Work, utc("2026-06-08T04:30:00Z")));
    // Home: from two in the afternoon until midnight; never in the morning.
    assert!(due(Bound::Home, utc("2026-12-07T19:20:00Z")));
    assert!(due(Bound::Home, utc("2026-12-07T23:59:00Z")));
    assert!(!due(Bound::Home, utc("2026-12-07T08:00:00Z")));
    assert!(!due(Bound::Home, utc("2026-12-05T19:20:00Z")));
}

#[test]
fn each_route_catches_its_own_live_train_and_moves_to_the_office_by_it() {
    let r = routes(&fixture("from_station.json"));
    let a = arrivals(&fixture("arrivals.json"));
    let on_platform = utc("2026-12-07T14:46:00Z");
    let c = catches(&r, &a, on_platform, &walk(14.0));
    // Three planned trains (14:47, 14:49, 14:53), three live ones.
    let departs: Vec<String> = c
        .iter()
        .map(|c| c.departs.format("%H:%M:%S").to_string())
        .collect();
    assert_eq!(departs, ["14:47:26", "14:49:56", "14:52:56"]);
    let first = &c[0];
    assert!(first.live);
    assert_eq!(first.line, "Metropolitan");
    assert_eq!(first.towards.as_deref(), Some("Aldgate"));
    // At the office 26 s later than the timetable's 14:58.
    assert_eq!(first.arrives, utc("2026-12-07T14:58:26Z"));
    assert_eq!(first.leave_by, first.departs - Duration::minutes(14));
}

#[test]
fn a_train_gone_before_the_platform_is_reached_is_not_offered() {
    let r = routes(&fixture("from_station.json"));
    let a = arrivals(&fixture("arrivals.json"));
    let c = catches(&r, &a, utc("2026-12-07T14:50:00Z"), &walk(14.0));
    assert!(c.iter().all(|c| c.departs >= utc("2026-12-07T14:50:00Z")));
    assert!(!c.is_empty());
}

#[test]
fn without_a_live_board_the_timetable_stands() {
    let r = routes(&fixture("from_station.json"));
    let c = catches(&r, &[], utc("2026-12-07T14:46:00Z"), &walk(14.0));
    assert_eq!(c.len(), 3);
    assert!(c.iter().all(|c| !c.live));
    assert_eq!(c[0].departs, utc("2026-12-07T14:47:00Z"));
}
