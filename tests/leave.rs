//! When to set off for the station, from a Transitous plan (invented start
//! and end points in Karlsruhe, arriving by 10:30Z).

use chrono::{DateTime, Utc};
use travel::leave::{FirstRide, pick};

const PLAN: &str = include_str!("fixtures/transitous/plan.json");
/// From Paris Gare de Lyon to Gare du Nord, there by 16:02Z.
const ACROSS: &str = include_str!("fixtures/transitous/across_lyon_nord.json");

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
fn fewer_changes_win_unless_more_leave_later_by_enough() {
    let now = utc("2026-12-29T08:00:00Z");
    let mut p: serde_json::Value = serde_json::from_str(ACROSS).unwrap();
    let mut without = |i: usize| {
        p["itineraries"].as_array_mut().unwrap().remove(i);
        let l = pick(&p, utc("2026-12-29T16:02:00Z"), now, now).unwrap();
        (l.at, l.ride.unwrap().line, l.then)
    };
    // Without the last train: by two at 15:37, or by one at 15:36.
    let direct = (utc("2026-12-29T15:36:00Z"), "RER D".to_string(), vec![]);
    assert_eq!(without(4), direct);
    // Without that one too, the next by one train is at 15:26.
    let by_two = (
        utc("2026-12-29T15:37:00Z"),
        "RER A".to_string(),
        vec!["RER B".to_string()],
    );
    assert_eq!(without(2), by_two);
}

#[test]
fn a_line_is_called_what_its_passengers_call_it() {
    let now = utc("2026-12-29T08:00:00Z");
    let mut p: serde_json::Value = serde_json::from_str(ACROSS).unwrap();
    let mut line = |key: &str, value: &str| {
        p["itineraries"][4]["legs"][1][key] = value.into();
        let l = pick(&p, utc("2026-12-29T16:02:00Z"), now, now).unwrap();
        l.ride.unwrap().line
    };
    assert_eq!(line("headsign", "Creil"), "RER D");
    assert_eq!(line("mode", "SUBWAY"), "Metro D");
    assert_eq!(line("displayName", "S8"), "S8");
    // Where a long-distance train's line has a number of its own, nobody
    // knows it.
    p["itineraries"][4]["legs"][1]["routeShortName"] = "79".into();
    let mut line = |name: &str| {
        p["itineraries"][4]["legs"][1]["displayName"] = name.into();
        let l = pick(&p, utc("2026-12-29T16:02:00Z"), now, now).unwrap();
        l.ride.unwrap().line
    };
    assert_eq!(line("ICE 314"), "ICE 314");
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
    use travel::leave::{Start, due, fresh, here, plannable, target};
    use travel::position::Position;
    use travel::walks::{Crossing, crossings};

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

    const PARIS: Geo = Geo {
        lat: 48.8443,
        lon: 2.3744,
    };

    /// What is planned at `now`, and from where.
    fn starts(all: &[travel::itinerary::Leg], far: &[Crossing], now: &str) -> Vec<(String, Start)> {
        plannable(all, far, utc(now))
            .into_iter()
            .map(|(l, start)| (l.name.clone().unwrap(), start))
            .collect()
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
        // Passing through it on the way to work is not being there for it.
        assert_eq!(
            here(&leg, at(48.9944, 8.4022, 242), utc("2030-03-07T06:40:00Z")),
            None
        );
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
        let home = train("RE 3", "2030-03-09T10:00:00Z", "2030-03-09T11:00:00Z");
        let mut all = [ice, onward, home];
        let owner = |name: &str| (name.to_string(), Start::Owner);
        // On the first train: only what begins a journey.
        assert_eq!(
            starts(&all, &[], "2030-03-07T11:00:00Z"),
            [owner("ICE 1"), owner("RE 3")]
        );
        // Off it, in a café: the connection is planned too.
        assert_eq!(starts(&all, &[], "2030-03-07T12:30:00Z").len(), 3);

        // Still on it at three, so late that the next has left: nobody sets
        // off from a train.
        all[0].status = Some(travel::status::Status {
            source: "Transitous".into(),
            checked_at: utc("2030-03-07T14:00:00Z"),
            departure: None,
            arrival: Some(travel::status::Call {
                scheduled: utc("2030-03-07T12:00:00Z"),
                expected: Some(utc("2030-03-07T15:20:00Z")),
                track: None,
                scheduled_track: None,
                cancelled: false,
            }),
            cancelled: false,
            real_time: true,
        });
        assert_eq!(starts(&all, &[], "2030-03-07T14:30:00Z").len(), 2);
    }

    #[test]
    fn a_change_across_town_is_planned_from_its_station_until_the_train_is_in() {
        let mut tgv = train("TGV 1", "2030-03-07T09:00:00Z", "2030-03-07T12:00:00Z");
        let mut onward = train("ES 2", "2030-03-07T15:00:00Z", "2030-03-07T16:30:00Z");
        tgv.to.as_mut().unwrap().geo = Some(PARIS);
        onward.from.as_mut().unwrap().geo = Some(Geo {
            lat: 48.8809,
            lon: 2.3553,
        });
        let all = [tgv, onward];
        let far = crossings(&all);
        let at = |now: &str| starts(&all, &far, now).remove(1).1;
        assert_eq!(at("2030-02-01T09:00:00Z"), Start::Station(PARIS));
        assert_eq!(at("2030-03-07T11:59:00Z"), Start::Station(PARIS));
        assert_eq!(at("2030-03-07T12:00:00Z"), Start::Owner);
    }

    #[test]
    fn planned_hourly_from_the_day_before_and_every_ten_minutes_near_it() {
        let by = utc("2030-03-07T10:00:00Z");
        for start in [Start::Owner, Start::Station(PARIS)] {
            let due = |last, now| due(by, start, last, now);
            assert!(due(None, by - Duration::hours(20)));
            let far = by - Duration::hours(20);
            assert!(!due(Some(far), far + Duration::minutes(59)));
            assert!(due(Some(far), far + Duration::hours(1)));
            let near = by - Duration::hours(2);
            assert!(!due(Some(near), near + Duration::minutes(9)));
            assert!(due(Some(near), near + Duration::minutes(10)));
            assert!(!due(None, by));
        }
    }

    #[test]
    fn from_a_station_it_is_planned_once_booked_and_then_daily() {
        let by = utc("2030-03-07T10:00:00Z");
        let weeks = by - Duration::days(30);
        assert!(!due(by, Start::Owner, None, weeks));
        assert!(due(by, Start::Station(PARIS), None, weeks));
        let again = |after| due(by, Start::Station(PARIS), Some(weeks), weeks + after);
        assert!(!again(Duration::hours(23)));
        assert!(again(Duration::hours(24)));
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
