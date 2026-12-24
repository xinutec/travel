//! The way home after a journey's last train: which train ends a journey,
//! when to plan, where from, and which way. The plan is a real answer from
//! King's Cross to a public point in Wembley (not anyone's home).

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use travel::homeward::{due, lasts, start};
use travel::itinerary::{Geo, Leg, legs};
use travel::leave::pick_soonest;
use travel::position::Position;

const PLAN: &str = include_str!("fixtures/transitous/plan_home.json");

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn train(n: &str, dep: &str, arr: &str) -> Leg {
    let one = json!([{"@type": "TrainReservation", "reservationNumber": format!("TEST{n}"),
        "reservationFor": {"@type": "TrainTrip", "trainNumber": n,
            "departureStation": {"@type": "TrainStation", "name": "A"},
            "arrivalStation": {"@type": "TrainStation", "name": "London St Pancras",
                "geo": {"latitude": 51.5308, "longitude": -0.1238}},
            "departureTime": {"@type": "QDateTime", "@value": dep},
            "arrivalTime": {"@type": "QDateTime", "@value": arr}}}]);
    legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0)
}

#[test]
fn the_way_home_is_the_soonest_and_fewer_changes_win_a_close_race() {
    let now = utc("2026-12-07T18:00:00Z");
    let w = pick_soonest(
        &serde_json::from_str(PLAN).unwrap(),
        utc("2026-12-07T18:30:00Z"),
        now,
        now,
    )
    .unwrap();
    // 19:15 with three rides loses to 19:16 with two: a minute is not worth a change.
    assert_eq!(w.at, utc("2026-12-07T18:31:00Z"));
    assert_eq!(w.arrives, Some(utc("2026-12-07T19:16:00Z")));
    assert_eq!(w.ride.as_ref().unwrap().line, "Metropolitan");
    assert_eq!(w.then, ["Bus 182"]);
    assert_eq!(w.car_arrives, Some(utc("2026-12-07T18:56:00Z")));
}

#[test]
fn a_journeys_last_train_is_the_one_nothing_follows_within_six_hours() {
    let ice = train("ICE 1", "2030-03-07T09:00:00Z", "2030-03-07T12:00:00Z");
    let es = train("ES 2", "2030-03-07T15:00:00Z", "2030-03-07T16:30:00Z");
    let next_week = train("ES 3", "2030-03-14T09:00:00Z", "2030-03-14T11:00:00Z");
    let all = [ice, es, next_week];
    let names: Vec<_> = lasts(&all)
        .iter()
        .map(|l| l.name.clone().unwrap())
        .collect();
    assert_eq!(names, ["ES 2", "ES 3"]);
}

#[test]
fn planned_from_departure_until_three_hours_after_arrival_every_ten_minutes() {
    let es = train("ES 2", "2030-03-07T15:00:00Z", "2030-03-07T16:30:00Z");
    assert!(!due(&es, None, utc("2030-03-07T14:59:00Z")));
    assert!(due(&es, None, utc("2030-03-07T15:00:00Z")));
    let last = utc("2030-03-07T16:00:00Z");
    assert!(!due(&es, Some(last), last + Duration::minutes(9)));
    assert!(due(&es, Some(last), last + Duration::minutes(10)));
    assert!(!due(&es, None, utc("2030-03-07T19:30:00Z")));
}

#[test]
fn on_board_from_the_station_then_from_where_you_are() {
    let es = train("ES 2", "2030-03-07T15:00:00Z", "2030-03-07T16:30:00Z");
    let pancras = Geo {
        lat: 51.5308,
        lon: -0.1238,
    };
    let cafe = Geo {
        lat: 51.53,
        lon: -0.12,
    };
    // On board: the station, five minutes after the train is in.
    let on_board = utc("2030-03-07T16:00:00Z");
    let pos = Some(Position {
        at: cafe,
        taken: on_board,
        accuracy_m: None,
    });
    let (from, at, _) = start(&es, pos, on_board).unwrap();
    assert_eq!((from, at), (pancras, utc("2030-03-07T16:35:00Z")));
    // Off it, with a fresh position: from there, now.
    let off = utc("2030-03-07T16:50:00Z");
    let pos = Some(Position {
        at: cafe,
        taken: off,
        accuracy_m: None,
    });
    assert_eq!(start(&es, pos, off).map(|s| (s.0, s.1)), Some((cafe, off)));
    // Off it, but the phone has said nothing for an hour: the station, now.
    let stale = Some(Position {
        at: cafe,
        taken: off - Duration::hours(1),
        accuracy_m: None,
    });
    assert_eq!(
        start(&es, stale, off).map(|s| (s.0, s.1)),
        Some((pancras, off))
    );
}
