//! When to set off for the station, from a Transitous plan (invented start
//! and end points in Karlsruhe, arriving by 10:30Z).

use chrono::{DateTime, Utc};
use travel::leave::{FirstRide, pick};

const PLAN: &str = include_str!("fixtures/transitous/plan.json");

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn plan() -> serde_json::Value {
    serde_json::from_str(PLAN).unwrap()
}

#[test]
fn the_latest_way_that_still_arrives_in_time_is_taken() {
    let now = utc("2026-12-06T08:00:00Z");
    let l = pick(&plan(), utc("2026-12-06T10:30:00Z"), now, now).unwrap();
    // The tram at 10:20 (arriving 10:30) beats the 10:01 walk and the S-Bahns.
    assert_eq!(l.at, utc("2026-12-06T10:18:00Z"));
    assert_eq!(
        l.ride,
        Some(FirstRide {
            line: "Tram 2".into(),
            from: "KA Marktplatz (Pyramide U)".into(),
            at: utc("2026-12-06T10:20:00Z"),
        })
    );
}

#[test]
fn a_way_arriving_too_late_is_no_way() {
    let now = utc("2026-12-06T08:00:00Z");
    // Be there by 10:20: the S4 (arriving 10:24) and the tram are too late.
    let l = pick(&plan(), utc("2026-12-06T10:20:00Z"), now, now).unwrap();
    assert_eq!(l.at, utc("2026-12-06T10:04:00Z"));
    assert_eq!(l.ride.unwrap().line, "S1");
}

#[test]
fn a_cancelled_ride_is_no_way() {
    let now = utc("2026-12-06T08:00:00Z");
    let mut p = plan();
    p["itineraries"][3]["legs"][1]["cancelled"] = serde_json::Value::Bool(true);
    let l = pick(&p, utc("2026-12-06T10:30:00Z"), now, now).unwrap();
    assert_eq!(l.at, utc("2026-12-06T10:11:00Z"));
}

#[test]
fn on_foot_when_walking_is_the_latest_way() {
    let now = utc("2026-12-06T08:00:00Z");
    let mut p = plan();
    p["itineraries"] = serde_json::json!([]);
    let l = pick(&p, utc("2026-12-06T10:30:00Z"), now, now).unwrap();
    assert_eq!(l.at, utc("2026-12-06T10:01:00Z"));
    assert_eq!(l.ride, None);
}

#[test]
fn nothing_arrives_in_time_says_nothing() {
    let now = utc("2026-12-06T08:00:00Z");
    assert_eq!(pick(&plan(), utc("2026-12-06T09:00:00Z"), now, now), None);
}

mod journeys {
    use chrono::Duration;
    use serde_json::json;
    use travel::itinerary::legs;
    use travel::leave::{due, firsts};

    use super::utc;

    fn train(n: &str, dep: &str, arr: &str) -> travel::itinerary::Leg {
        let one = json!([{
            "@type": "TrainReservation", "reservationNumber": format!("TEST{n}"),
            "reservationFor": {"@type": "TrainTrip", "trainNumber": n,
                "departureStation": {"@type": "TrainStation", "name": "A"},
                "arrivalStation": {"@type": "TrainStation", "name": "B"},
                "departureTime": {"@type": "QDateTime", "@value": dep},
                "arrivalTime": {"@type": "QDateTime", "@value": arr}}
        }]);
        legs(&one.to_string(), 1).unwrap().remove(0)
    }

    #[test]
    fn a_connection_is_not_a_journeys_first_leg() {
        let ice = train("ICE 1", "2030-03-07T09:00:00Z", "2030-03-07T12:00:00Z");
        let onward = train("ES 2", "2030-03-07T13:30:00Z", "2030-03-07T15:00:00Z");
        let home = train("RE 3", "2030-03-09T10:00:00Z", "2030-03-09T11:00:00Z");
        let all = [ice, onward, home];
        let names: Vec<_> = firsts(&all)
            .iter()
            .map(|l| l.name.clone().unwrap())
            .collect();
        assert_eq!(names, ["ICE 1", "RE 3"]);
    }

    #[test]
    fn planned_from_three_hours_before_and_again_every_ten_minutes() {
        let by = utc("2030-03-07T10:00:00Z");
        assert!(!due(by, None, by - Duration::hours(4)));
        assert!(due(by, None, by - Duration::hours(2)));
        let last = by - Duration::hours(2);
        assert!(!due(by, Some(last), last + Duration::minutes(9)));
        assert!(due(by, Some(last), last + Duration::minutes(10)));
        assert!(!due(by, None, by));
    }
}
