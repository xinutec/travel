//! Live status from Transitous: which run is the booked train, and what its
//! trip says about the stops you board and leave at. The answers have the
//! live service's shape for a TGV 45 minutes late; the trains, ids and times
//! are invented.

use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use travel::itinerary::{Geo, Kind, Leg, Place, When, legs};
use travel::status::poll::due;
use travel::status::transitous::{Run, Train, pick, read};

const STOPTIMES: &str = include_str!("fixtures/transitous/stoptimes.json");
const TRIP: &str = include_str!("fixtures/transitous/trip.json");

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn place(name: &str, geo: Option<(f64, f64)>) -> Place {
    Place {
        name: name.into(),
        town: None,
        country: None,
        geo: geo.map(|(lat, lon)| Geo { lat, lon }),
    }
}

/// A booked train as the mail gives it: a wall time in its zone.
fn booked() -> Leg {
    let one = json!([{
        "@type": "TrainReservation",
        "reservationNumber": "TESTAA",
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "TGV INOUI 9999",
            "departureStation": {"@type": "TrainStation", "name": "PARIS EST"},
            "arrivalStation": {"@type": "TrainStation", "name": "KARLSRUHE HBF"},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T15:55:00+01:00", "timezone": "Europe/Paris"},
            "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-07T18:34:00+01:00", "timezone": "Europe/Berlin"}
        }
    }]);
    legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0)
}

fn json(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

#[test]
fn a_booked_train_knows_its_number_instant_and_key() {
    let leg = booked();
    assert_eq!(leg.train_number(), Some("9999"));
    assert_eq!(leg.starts.instant(), Some(utc("2030-03-07T14:55:00Z")));
    assert_eq!(leg.key().as_deref(), Some("Train|TESTAA|2030-03-07|9999"));

    let wall = When {
        local: Some("2030-03-07T15:55".into()),
        zone: None,
        utc: None,
    };
    assert_eq!(
        wall.instant(),
        None,
        "a wall time with no zone is no instant"
    );

    let mut stay = booked();
    stay.kind = Kind::Lodging;
    assert_eq!(stay.key(), None, "only a train is looked up");
}

#[test]
fn the_run_is_the_one_whose_timetable_matches_the_booking() {
    let run = pick(
        &json(STOPTIMES),
        Train::Number("9999"),
        utc("2030-03-07T14:55:00Z"),
    )
    .unwrap();
    // Two feeds list the train; the one with real-time data leads.
    assert_eq!(run.trip_id, "20300307_15:55_fr-sncf_TEST9999");
    assert_eq!(run.stop_id, "fr-sncf_PARIS_EST");
}

#[test]
fn a_timetable_an_hour_off_is_not_the_train() {
    // Same number, same station, wrong timetable, in a feed with no known
    // fault: no status beats a wrong one.
    assert_eq!(
        pick(
            &json(STOPTIMES),
            Train::Number("9999"),
            utc("2030-03-07T15:55:00Z")
        ),
        None
    );
    assert_eq!(
        pick(
            &json(STOPTIMES),
            Train::Number("1234"),
            utc("2030-03-07T14:55:00Z")
        ),
        None
    );
}

fn run() -> Run {
    Run {
        trip_id: "20300307_15:55_fr-sncf_TEST9999".into(),
        stop_id: "fr-sncf_PARIS_EST".into(),
    }
}

#[test]
fn the_trip_gives_the_boarding_and_the_alighting_stop() {
    let mut leg = booked();
    leg.to = Some(place("KARLSRUHE HBF", Some((48.9933, 8.4021))));
    let now = utc("2030-03-07T15:00:00Z");
    let s = read(&json(TRIP), &run(), &leg, now).unwrap();
    assert_eq!(s.source, "Transitous");
    assert_eq!(s.checked_at, now);
    assert!(s.real_time);
    assert!(!s.cancelled);

    let dep = s.departure.unwrap();
    assert_eq!(dep.scheduled, utc("2030-03-07T14:55:00Z"));
    assert_eq!(dep.expected, Some(utc("2030-03-07T15:40:00Z")));

    let arr = s.arrival.unwrap();
    assert_eq!(
        arr.scheduled,
        utc("2030-03-07T17:34:00Z"),
        "Karlsruhe, not the end of the run"
    );
    assert_eq!(arr.expected, Some(utc("2030-03-07T18:34:00Z")));
    assert_eq!(arr.track.as_deref(), Some("10"));
    assert_eq!(arr.scheduled_track.as_deref(), Some("9"));
}

#[test]
fn without_coordinates_the_stop_is_found_by_name() {
    let leg = booked(); // "KARLSRUHE HBF", no geo
    let s = read(&json(TRIP), &run(), &leg, Utc::now()).unwrap();
    assert_eq!(s.arrival.unwrap().scheduled, utc("2030-03-07T17:34:00Z"));
}

#[test]
fn a_stop_before_boarding_is_never_the_arrival() {
    let mut leg = booked();
    // Boarding at Strasbourg, "arriving" at Paris: not on this run's way.
    leg.starts = When {
        local: None,
        zone: None,
        utc: Some(utc("2030-03-07T16:46:00Z")),
    };
    leg.to = Some(place("Paris Est", None));
    let strasbourg = Run {
        stop_id: "fr-sncf_STRASBOURG".into(),
        ..run()
    };
    let s = read(&json(TRIP), &strasbourg, &leg, Utc::now()).unwrap();
    assert_eq!(s.arrival, None);
}

#[test]
fn a_timetable_without_real_time_predicts_nothing() {
    let mut trip = json(TRIP);
    trip["legs"][0]["realTime"] = json!(false);
    let s = read(&trip, &run(), &booked(), Utc::now()).unwrap();
    assert!(!s.real_time);
    assert_eq!(s.departure.unwrap().expected, None);
}

#[test]
fn a_cancelled_call_cancels_the_leg() {
    let mut trip = json(TRIP);
    trip["legs"][0]["from"]["cancelled"] = json!(true);
    assert!(
        read(&trip, &run(), &booked(), Utc::now())
            .unwrap()
            .cancelled
    );
}

#[test]
fn a_train_is_looked_up_hourly_the_day_before_then_often_until_it_arrives() {
    let leg = booked();
    let dep = utc("2030-03-07T14:55:00Z");
    let at = |h: i64, m: i64| dep + Duration::hours(h) + Duration::minutes(m);

    assert!(!due(&leg, None, at(-25, 0)), "more than a day ahead");
    assert!(due(&leg, None, at(-20, 0)));
    assert!(
        !due(&leg, Some(at(-20, 0)), at(-20, 30)),
        "hourly the day before"
    );
    assert!(due(&leg, Some(at(-20, 0)), at(-19, 0)));

    assert!(
        due(&leg, Some(at(-1, 0)), at(-1, 0) + Duration::minutes(2)),
        "every 2 min near it"
    );
    assert!(!due(
        &leg,
        Some(at(-1, 0)),
        at(-1, 0) + Duration::minutes(1)
    ));

    // Booked to arrive 17:34Z; half an hour after, it is over.
    assert!(due(&leg, None, utc("2030-03-07T17:50:00Z")));
    assert!(!due(&leg, None, utc("2030-03-07T18:10:00Z")));
}

#[test]
fn a_late_train_is_followed_until_its_expected_arrival() {
    let mut leg = booked();
    leg.status = Some(read(&json(TRIP), &run(), &booked(), Utc::now()).unwrap());
    // Expected at Karlsruhe 18:34Z, an hour after its booked arrival.
    assert!(due(&leg, None, utc("2030-03-07T18:50:00Z")));
    assert!(!due(&leg, None, utc("2030-03-07T19:10:00Z")));
}

#[test]
fn of_an_email_and_a_look_up_the_newer_word_wins() {
    use travel::status::newer;
    let at = |h| {
        let mut s = read(&json(TRIP), &run(), &booked(), utc("2030-03-07T00:00:00Z")).unwrap();
        s.checked_at = utc(&format!("2030-03-07T{h:02}:00:00Z"));
        s
    };
    assert_eq!(newer(Some(at(9)), Some(at(10))), Some(at(10)));
    assert_eq!(newer(Some(at(11)), Some(at(10))), Some(at(11)));
    assert_eq!(newer(None, Some(at(10))), Some(at(10)));
    assert_eq!(newer(Some(at(9)), None), Some(at(9)));
}

#[test]
fn a_timetable_looked_up_later_does_not_silence_an_email_but_adds_its_platforms() {
    use travel::status::newer;
    let mut leg = eurostar();
    leg.to = Some(place("Paris Gare du Nord", Some((48.8809, 2.3553))));
    let run = pick(
        &json(include_str!("fixtures/transitous/eurostar_stoptimes.json")),
        Train::Number("9998"),
        utc("2030-03-07T11:31:00Z"),
    )
    .unwrap();
    // Eurostar's feed has the platforms, and never a word on a delay.
    let trip = json(include_str!("fixtures/transitous/eurostar_trip.json"));
    let timetable = read(&trip, &run, &leg, utc("2030-03-07T11:30:00Z")).unwrap();
    assert!(!timetable.real_time);
    let mut email = timetable.clone();
    email.source = "Eurostar email".into();
    email.checked_at = utc("2030-03-07T11:00:00Z");
    email.real_time = true;
    let (leaves, arrives) = (utc("2030-03-07T11:56:00Z"), utc("2030-03-07T14:16:00Z"));
    let departure = email.departure.as_mut().unwrap();
    departure.expected = Some(leaves);
    departure.track = None;
    email.arrival.as_mut().unwrap().expected = Some(arrives);

    let both = newer(Some(email.clone()), Some(timetable.clone())).unwrap();
    assert_eq!(
        newer(Some(timetable.clone()), Some(email.clone())).unwrap(),
        both
    );
    assert_eq!(
        (both.source.as_str(), both.real_time),
        ("Eurostar email", true)
    );
    let departure = both.departure.unwrap();
    assert_eq!(
        (departure.expected, departure.track.as_deref()),
        (Some(leaves), Some("9"))
    );
    assert_eq!(both.arrival.unwrap().expected, Some(arrives));

    // A delay that began on the way: the email says only when it is in.
    email.departure = None;
    let both = newer(Some(email), Some(timetable.clone())).unwrap();
    assert_eq!(both.departure, timetable.departure);
    assert_eq!(both.arrival.unwrap().expected, Some(arrives));
}

/// Eurostar's 9998 as booked: 11:31 London to 14:51 Paris (13:51Z).
fn eurostar() -> Leg {
    let one = json!([{
        "@type": "TrainReservation",
        "reservationNumber": "TESTES",
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "Eurostar 9998",
            "departureStation": {"@type": "TrainStation", "name": "London St Pancras Int'l"},
            "arrivalStation": {"@type": "TrainStation", "name": "Paris Gare du Nord"},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T11:31:00+00:00", "timezone": "Europe/London"},
            "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-07T14:51:00+01:00", "timezone": "Europe/Paris"}
        }
    }]);
    legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0)
}

#[test]
fn eurostars_feed_read_in_the_wrong_zone_is_corrected_and_still_checked() {
    let stoptimes = json(include_str!("fixtures/transitous/eurostar_stoptimes.json"));
    let trip = json(include_str!("fixtures/transitous/eurostar_trip.json"));
    let booked = utc("2030-03-07T11:31:00Z");
    let run =
        pick(&stoptimes, Train::Number("9998"), booked).expect("listed an hour early, corrected");

    let mut leg = eurostar();
    leg.to = Some(place("Paris Gare du Nord", Some((48.8809, 2.3553))));
    let s = read(&trip, &run, &leg, Utc::now()).unwrap();
    let dep = s.departure.unwrap();
    assert_eq!(dep.scheduled, booked);
    assert_eq!(dep.track.as_deref(), Some("9"));
    assert_eq!(s.arrival.unwrap().scheduled, utc("2030-03-07T13:51:00Z"));

    // Two hours off is not the known fault.
    assert_eq!(
        pick(
            &stoptimes,
            Train::Number("9998"),
            utc("2030-03-07T12:31:00Z")
        ),
        None
    );
    // A booking the run no longer matches (moved to another train time).
    let mut moved = leg.clone();
    moved.starts.utc = Some(utc("2030-03-07T12:01:00Z"));
    assert_eq!(read(&trip, &run, &moved, Utc::now()), None);
}

#[test]
fn a_feed_that_is_fixed_matches_as_listed() {
    // The day the feed is right, the listed time is the booked one and no
    // correction is applied.
    let fixed = include_str!("fixtures/transitous/eurostar_stoptimes.json")
        .replace("2030-03-07T10:31:00Z", "2030-03-07T11:31:00Z");
    let run = pick(
        &json(&fixed),
        Train::Number("9998"),
        utc("2030-03-07T11:31:00Z"),
    )
    .unwrap();
    let trip = include_str!("fixtures/transitous/eurostar_trip.json")
        .replace("2030-03-07T10:31:00Z", "2030-03-07T11:31:00Z")
        .replace("2030-03-07T12:51:00Z", "2030-03-07T13:51:00Z");
    let mut leg = eurostar();
    leg.to = Some(place("Paris Gare du Nord", Some((48.8809, 2.3553))));
    let s = read(&json(&trip), &run, &leg, Utc::now()).unwrap();
    assert_eq!(s.arrival.unwrap().scheduled, utc("2030-03-07T13:51:00Z"));
}

#[test]
fn a_booking_without_a_number_is_matched_by_its_operator_and_minute() {
    // Eurostar's confirmations name no train: the leg is keyed by its time.
    let mut leg = eurostar();
    leg.name = None;
    assert_eq!(
        leg.key().as_deref(),
        Some("Train|TESTES|2030-03-07|at 11:31")
    );
    leg.provider = Some("Eurostar".into());
    assert_eq!(Train::of(&leg), Some(Train::Operator("Eurostar")));

    let stoptimes = json(include_str!("fixtures/transitous/eurostar_stoptimes.json"));
    let booked = utc("2030-03-07T11:31:00Z");
    assert!(pick(&stoptimes, Train::Operator("Eurostar"), booked).is_some());
    assert_eq!(
        pick(&stoptimes, Train::Operator("Thameslink"), booked),
        None
    );
}

#[test]
fn the_correction_is_only_for_trips_from_london_and_as_listed_wins() {
    // From Paris the feed is right. A Eurostar an hour before the booked one
    // must not pass for it by the London correction.
    let from_paris = |trip: &str, at: &str| {
        json!({
            "place": {"name": "Paris-Nord", "stopId": "es_paris_nord", "lat": 48.8809, "lon": 2.3553,
                      "scheduledDeparture": at, "departure": at},
            "agencyName": "Eurostar", "tripShortName": trip, "realTime": false,
            "tripFrom": {"name": "Paris-Nord", "tz": "Europe/Paris"},
            "tripId": format!("20300310_x_fr-eurostar-gtfs-plan-de-transport-et-temps-reel_{trip}")
        })
    };
    let booked = utc("2030-03-10T16:06:00Z");
    let earlier = json!({"stopTimes": [from_paris("9045", "2030-03-10T15:06:00Z")]});
    assert_eq!(pick(&earlier, Train::Operator("Eurostar"), booked), None);
    let both = json!({"stopTimes": [
        from_paris("9045", "2030-03-10T15:06:00Z"),
        from_paris("9047", "2030-03-10T16:06:00Z"),
    ]});
    let run = pick(&both, Train::Operator("Eurostar"), booked).unwrap();
    assert!(run.trip_id.ends_with("_9047"));
}
