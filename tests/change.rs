//! A change of trains: which ride leads to which, and the minutes left over
//! between them. Trains and times are invented.

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use travel::be_there::be_there;
use travel::change::{meeting, pairs};
use travel::itinerary::{Geo, Kind, Leg, legs};
use travel::leave::Leave;
use travel::status::{Call, Status};
use travel::walks::Walk;

fn utc(time: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("2030-03-07T{time}:00Z"))
        .unwrap()
        .with_timezone(&Utc)
}

/// A train of 7 March, its times in UTC.
fn train(name: &str, (from, dep): (&str, &str), (to, arr): (&str, &str)) -> Leg {
    let one = json!([{"@type": "TrainReservation", "reservationNumber": format!("TEST{name}"),
        "reservationFor": {"@type": "TrainTrip", "trainNumber": name,
            "departureStation": {"@type": "TrainStation", "name": from},
            "arrivalStation": {"@type": "TrainStation", "name": to},
            "departureTime": {"@type": "QDateTime", "@value": utc(dep).to_rfc3339()},
            "arrivalTime": {"@type": "QDateTime", "@value": utc(arr).to_rfc3339()}}}]);
    let mut leg = legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0);
    leg.be_there = be_there(&leg);
    leg
}

/// `leg`, both its ends `minutes` later than booked.
fn late(mut leg: Leg, minutes: i64) -> Leg {
    let call = |at: Option<DateTime<Utc>>| {
        at.map(|t| Call {
            scheduled: t,
            expected: Some(t + Duration::minutes(minutes)),
            track: None,
            scheduled_track: None,
            cancelled: false,
        })
    };
    leg.status = Some(Status {
        source: "Transitous".into(),
        checked_at: utc("08:00"),
        departure: call(leg.starts.instant()),
        arrival: call(leg.ends.instant()),
        cancelled: false,
        real_time: true,
    });
    leg
}

fn ice() -> Leg {
    train("ICE 1", ("Karlsruhe Hbf", "09:00"), ("Köln Hbf", "11:00"))
}

fn onward() -> Leg {
    train("ICE 2", ("Köln Hbf", "11:20"), ("Bruxelles-Midi", "13:10"))
}

/// A Eurostar from Paris Gare du Nord, due an hour before it leaves.
fn eurostar(dep: &str) -> Leg {
    let mut leg = train(
        "9998",
        ("Paris Gare du Nord", dep),
        ("London St Pancras", "18:30"),
    );
    leg.provider = Some("Eurostar".into());
    leg.starts.zone = Some("Europe/Paris".into());
    leg.be_there = be_there(&leg);
    leg
}

fn names(all: &[Leg]) -> Vec<(&str, &str)> {
    let name = |i: usize| all[i].name.as_deref().unwrap();
    pairs(all)
        .into_iter()
        .map(|(a, b)| (name(a), name(b)))
        .collect()
}

fn spare(a: &Leg, b: &Leg) -> Option<i64> {
    meeting(a, b, Duration::zero()).map(|m| m.spare)
}

#[test]
fn a_ride_leads_to_the_next_one_on_the_same_journey() {
    let evening = train("ICE 3", ("Bruxelles-Midi", "19:30"), ("Köln Hbf", "21:20"));
    // Köln within the hour; the train back leaves over six hours after Brussels.
    assert_eq!(names(&[ice(), onward(), evening]), [("ICE 1", "ICE 2")]);
}

#[test]
fn a_cancelled_ride_is_passed_over() {
    let mut gone = onward();
    let next = train("ICE 4", ("Köln Hbf", "12:20"), ("Bruxelles-Midi", "14:10"));
    gone.cancelled = true;
    assert_eq!(names(&[ice(), gone, next.clone()]), [("ICE 1", "ICE 4")]);
    // By the operator's live word as much as by the booking.
    let mut gone = late(onward(), 0);
    gone.status.as_mut().unwrap().cancelled = true;
    assert_eq!(names(&[ice(), gone, next]), [("ICE 1", "ICE 4")]);
}

#[test]
fn one_missed_by_the_delay_is_still_the_one_it_leads_to() {
    assert_eq!(names(&[late(ice(), 90), onward()]), [("ICE 1", "ICE 2")]);
}

#[test]
fn trains_booked_for_the_same_hours_are_no_change() {
    let instead = train("ICE 5", ("Karlsruhe Hbf", "10:00"), ("Köln Hbf", "12:00"));
    assert_eq!(names(&[ice(), instead]), []);
}

#[test]
fn at_one_station_it_is_from_the_arrival_to_the_departure() {
    assert_eq!(spare(&ice(), &onward()), Some(20));
    assert_eq!(spare(&late(ice(), 12), &onward()), Some(8));
    assert_eq!(spare(&late(ice(), 25), &onward()), Some(-5));
    // The next train late too: it is still made.
    assert_eq!(spare(&late(ice(), 25), &late(onward(), 10)), Some(5));
}

#[test]
fn where_the_operator_says_when_to_be_there_it_is_until_then() {
    let into = train(
        "ICE 1",
        ("Karlsruhe Hbf", "09:00"),
        ("Paris Gare du Nord", "12:00"),
    );
    // Due at 13:00 for the 14:00.
    assert_eq!(spare(&into, &eurostar("14:00")), Some(60));
    // Its gates keep to the booked time: a delay can shrink again.
    assert_eq!(spare(&into, &late(eurostar("14:00"), 20)), Some(60));
}

/// The walk from Est to Nord.
fn walk(minutes: u32) -> Walk {
    Walk {
        from: "Paris Est".into(),
        minutes,
        metres: 734,
        via: vec![],
        stairs: true,
        line: vec![],
    }
}

#[test]
fn on_foot_it_is_from_door_to_door() {
    let into = train("ICE 1", ("Karlsruhe Hbf", "09:00"), ("Paris Est", "12:00"));
    let mut on = eurostar("14:00");
    on.walk = Some(walk(11));
    // Off the train five minutes, the walk, and there by 13:00.
    assert_eq!(spare(&into, &on), Some(44));
    // Nothing advised: at the station ten minutes before.
    let mut plain = train("RE 1", ("Paris Gare du Nord", "13:00"), ("Creil", "13:30"));
    plain.walk = Some(walk(11));
    assert_eq!(spare(&into, &plain), Some(34));
}

/// The last ride across that is there in time, a quarter of an hour's.
fn leave(at: &str) -> Leave {
    Leave {
        at: utc(at),
        arrives: Some(utc(at) + Duration::minutes(15)),
        ride: None,
        then: vec![],
        by_car: None,
        car_arrives: None,
        until: None,
        planned_at: utc("08:00"),
        position_at: utc("08:00"),
    }
}

#[test]
fn across_town_it_is_until_the_last_ride_that_is_there_in_time() {
    let into = train(
        "TGV 1",
        ("Lyon Part Dieu", "09:00"),
        ("Paris Gare de Lyon", "12:00"),
    );
    let mut on = eurostar("14:00");
    on.leave = Some(leave("12:42"));
    assert_eq!(spare(&into, &on), Some(37));
    assert_eq!(spare(&late(into.clone(), 45), &on), Some(-8));
    // A train nobody says when to be there for: its delay is time won.
    let mut plain = train("RE 1", ("Paris Gare du Nord", "13:00"), ("Creil", "13:30"));
    plain.leave = Some(leave("12:32"));
    assert_eq!(spare(&into, &plain), Some(27));
    assert_eq!(spare(&into, &late(plain, 15)), Some(42));
}

#[test]
fn it_is_missed_when_its_last_moment_is_past() {
    let missed = |a: &Leg, b: &Leg| meeting(a, b, Duration::zero()).unwrap().missed();
    assert!(!missed(&late(ice(), 20), &onward()));
    assert!(missed(&late(ice(), 21), &onward()));
    // Late for the hour Eurostar asks for, and in time for the train itself.
    let into = train("ICE 1", ("Karlsruhe Hbf", "09:00"), ("Paris Est", "12:00"));
    let mut on = eurostar("14:00");
    on.walk = Some(walk(11));
    assert!(!missed(&late(into.clone(), 104), &on));
    assert!(missed(&late(into.clone(), 105), &on));
    // Where its gates close before that, not later than they do.
    on.be_there.as_mut().unwrap().gates = Some(utc("13:30"));
    assert!(!missed(&late(into.clone(), 74), &on));
    assert!(missed(&late(into.clone(), 75), &on));
    // Across town: a quarter of an hour's ride, whenever the owner gets to it.
    on.walk = None;
    on.leave = Some(leave("12:42"));
    assert!(!missed(&late(into.clone(), 70), &on));
    assert!(missed(&late(into, 71), &on));
}

#[test]
fn between_two_flights_it_is_until_the_gate_not_the_hours_an_airport_asks() {
    let flight = |mut leg: Leg| {
        leg.kind = Kind::Flight;
        leg.provider = Some("SWISS".into());
        leg.be_there = be_there(&leg);
        leg
    };
    let into = flight(train(
        "LX 1",
        ("Rome", "08:30"),
        ("Zürich Airport", "10:00"),
    ));
    let on = flight(train(
        "LX 2",
        ("Zürich Airport", "11:00"),
        ("Oslo", "13:20"),
    ));
    assert_eq!(on.be_there.as_ref().unwrap().utc, utc("09:00"));
    assert_eq!(spare(&into, &on), Some(45));
    assert!(
        meeting(&late(into, 46), &on, Duration::zero())
            .unwrap()
            .missed()
    );
}

#[test]
fn a_late_start_with_no_word_on_the_arrival_says_nothing() {
    let mut a = late(ice(), 25);
    a.status
        .as_mut()
        .unwrap()
        .arrival
        .as_mut()
        .unwrap()
        .expected = None;
    assert_eq!(spare(&a, &onward()), None);
    // On time, the timetable is as good a word as any.
    let mut a = late(ice(), 2);
    a.status
        .as_mut()
        .unwrap()
        .arrival
        .as_mut()
        .unwrap()
        .expected = None;
    assert_eq!(spare(&a, &onward()), Some(20));
}

#[test]
fn a_way_across_that_is_not_known_says_nothing() {
    let into = train(
        "TGV 1",
        ("Lyon Part Dieu", "09:00"),
        ("Paris Gare de Lyon", "12:00"),
    );
    assert_eq!(spare(&into, &eurostar("14:00")), None);
}

#[test]
fn two_names_of_one_station_are_one_station() {
    let mut into = train("TGV 1", ("Lille", "10:00"), ("Paris Nord", "12:00"));
    let mut on = eurostar("14:00");
    let nord = |lat| Some(Geo { lat, lon: 2.3553 });
    into.to.as_mut().unwrap().geo = nord(48.8809);
    on.from.as_mut().unwrap().geo = nord(48.8815);
    assert_eq!(spare(&into, &on), Some(60));
}
