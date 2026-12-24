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
    // The tram at 10:20 (arriving 10:30) beats the 10:01 walk and the S-Bahns;
    // driving is apart, the latest drive arriving in time.
    assert_eq!(l.at, utc("2026-12-06T10:18:00Z"));
    assert_eq!(l.arrives, Some(utc("2026-12-06T10:30:00Z")));
    assert!(l.then.is_empty());
    assert_eq!(l.by_car, Some(utc("2026-12-06T10:25:00Z")));
    assert_eq!(l.car_arrives, Some(utc("2026-12-06T10:30:00Z")));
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
fn a_change_is_named() {
    let now = utc("2026-12-06T08:00:00Z");
    let mut p = plan();
    // The tram's way gains a second ride after the first.
    let second = serde_json::json!({"mode": "BUS", "startTime": "2026-12-06T10:27:00Z",
        "endTime": "2026-12-06T10:29:00Z", "from": {"name": "Hbf Süd"}, "to": {"name": "Hbf"},
        "routeShortName": "62", "cancelled": false});
    p["itineraries"][3]["legs"]
        .as_array_mut()
        .unwrap()
        .insert(2, second);
    let l = pick(&p, utc("2026-12-06T10:30:00Z"), now, now).unwrap();
    assert_eq!(l.ride.unwrap().line, "Tram 2");
    assert_eq!(l.then, ["Bus 62"]);
}

#[test]
fn a_plan_stored_before_arrivals_were_kept_still_reads() {
    let old = r#"{"at":"2026-12-06T10:22:00Z","ride":null,"by_car":null,
        "planned_at":"2026-12-05T22:16:13Z","position_at":"2026-12-05T22:15:00Z"}"#;
    let l: travel::leave::Leave = serde_json::from_str(old).unwrap();
    assert_eq!((l.arrives, l.then.len(), l.car_arrives), (None, 0, None));
}

#[test]
fn a_way_arriving_too_late_is_no_way() {
    let now = utc("2026-12-06T08:00:00Z");
    // Be there by 10:20: the S4 (arriving 10:24) and the tram are too late.
    let l = pick(&plan(), utc("2026-12-06T10:20:00Z"), now, now).unwrap();
    assert_eq!(l.at, utc("2026-12-06T10:04:00Z"));
    assert_eq!(l.ride.unwrap().line, "S1");
    assert_eq!(l.by_car, Some(utc("2026-12-06T10:10:00Z")));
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
fn a_walk_marked_cancelled_does_not_cancel_the_way() {
    let now = utc("2026-12-06T08:00:00Z");
    let mut p = plan();
    // Transitous marks walks between rides `cancelled`; the tram still runs.
    p["itineraries"][3]["legs"][0]["cancelled"] = serde_json::Value::Bool(true);
    let l = pick(&p, utc("2026-12-06T10:30:00Z"), now, now).unwrap();
    assert_eq!(l.at, utc("2026-12-06T10:18:00Z"));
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
    use travel::be_there::{BeThere, Source};
    use travel::itinerary::Geo;
    use travel::itinerary::legs;
    use travel::leave::{due, firsts, fresh, here, plannable, target};
    use travel::position::Position;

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
        legs(&one.to_string(), travel::ids::SourceMessageId(1))
            .unwrap()
            .remove(0)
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
    fn here_is_a_fresh_position_at_the_station_before_the_train_leaves() {
        let mut leg = train("ICE 1", "2030-03-07T11:00:00Z", "2030-03-07T13:00:00Z");
        leg.from.as_mut().unwrap().geo = Some(Geo {
            lat: 48.9935,
            lon: 8.4022,
        });
        let now = utc("2030-03-07T10:40:00Z");
        let at = |lat: f64, lon: f64, mins_ago: i64| {
            Some(Position {
                at: Geo { lat, lon },
                taken: now - Duration::minutes(mins_ago),
                accuracy_m: None,
            })
        };
        // 100 m away, two minutes ago: there, as of that fix.
        assert_eq!(
            here(&leg, at(48.9944, 8.4022, 2), now),
            Some(now - Duration::minutes(2))
        );
        // A kilometre away; or there, but forty minutes ago: not there.
        assert_eq!(here(&leg, at(49.0035, 8.4022, 2), now), None);
        assert_eq!(here(&leg, at(48.9944, 8.4022, 40), now), None);
        // Once the train has left, nobody is "at" its station for it.
        assert_eq!(
            here(&leg, at(48.9944, 8.4022, 2), utc("2030-03-07T11:01:00Z")),
            None
        );
        // A station nobody placed: unknown, so not there.
        leg.from.as_mut().unwrap().geo = None;
        assert_eq!(here(&leg, at(48.9944, 8.4022, 2), now), None);
    }

    #[test]
    fn a_connection_is_planned_once_the_train_before_it_has_arrived() {
        let ice = train("ICE 1", "2030-03-07T09:00:00Z", "2030-03-07T12:00:00Z");
        let onward = train("ES 2", "2030-03-07T15:00:00Z", "2030-03-07T16:30:00Z");
        let all = [ice, onward];
        let names = |now: &str| -> Vec<String> {
            plannable(&all, utc(now))
                .iter()
                .map(|l| l.name.clone().unwrap())
                .collect()
        };
        // On the first train: only the journey's first is plannable.
        assert_eq!(names("2030-03-07T11:00:00Z"), ["ICE 1"]);
        // Off it, in a café: the connection is planned too.
        assert_eq!(names("2030-03-07T12:30:00Z"), ["ICE 1", "ES 2"]);
    }

    #[test]
    fn planned_hourly_from_the_day_before_and_every_ten_minutes_near_it() {
        let by = utc("2030-03-07T10:00:00Z");
        assert!(!due(by, None, by - Duration::hours(25)));
        assert!(due(by, None, by - Duration::hours(20)));
        let far = by - Duration::hours(20);
        assert!(!due(by, Some(far), far + Duration::minutes(59)));
        assert!(due(by, Some(far), far + Duration::hours(1)));
        let near = by - Duration::hours(2);
        assert!(!due(by, Some(near), near + Duration::minutes(9)));
        assert!(due(by, Some(near), near + Duration::minutes(10)));
        assert!(!due(by, None, by));
    }

    #[test]
    fn the_evening_before_an_older_position_will_do() {
        let by = utc("2030-03-07T10:00:00Z");
        let evening = by - Duration::hours(14);
        assert!(fresh(by, evening - Duration::minutes(90), evening));
        assert!(!fresh(by, evening - Duration::hours(3), evening));
        let near = by - Duration::hours(1);
        assert!(fresh(by, near - Duration::minutes(20), near));
        assert!(!fresh(by, near - Duration::minutes(40), near));
    }

    #[test]
    fn with_nothing_advised_the_plan_aims_ten_minutes_before_the_train() {
        let dep = utc("2030-03-07T10:00:00Z");
        let at_dep = BeThere {
            utc: dep,
            source: Source::Departure,
            says: None,
            gates: None,
        };
        assert_eq!(target(&at_dep), dep - Duration::minutes(10));
        let advised = BeThere {
            utc: dep,
            source: Source::Operator,
            says: None,
            gates: None,
        };
        assert_eq!(target(&advised), dep);
    }
}
