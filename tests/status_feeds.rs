//! One train, two feeds: the ICE 9590 Karlsruhe → Paris Est on 6 December
//! 2026, as Transitous had it at 11:07 CET (fixtures saved then). SNCF's copy
//! runs to Paris but put a flat 30 minutes on every stop from Frankfurt; DB's
//! copy (DELFI) ends at Strasbourg but measured the train: 17 late leaving
//! Karlsruhe. The departure comes from DB's, the Paris arrival from SNCF's.

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use travel::itinerary::{Leg, legs};
use travel::status::transitous::{Run, Train, combine, feed_country, pick_local, read};

const STOPTIMES: &str = include_str!("fixtures/transitous/ice9590_stoptimes.json");
const SNCF: &str = include_str!("fixtures/transitous/ice9590_trip_sncf.json");
const DELFI: &str = include_str!("fixtures/transitous/ice9590_trip_delfi.json");

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn json(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

/// The booking as DB's ticket gave it: no coordinates, the country known.
fn ice() -> Leg {
    let one = json!([{
        "@type": "TrainReservation",
        "reservationNumber": "TESTIC",
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "ICE 9590",
            "departureStation": {"@type": "TrainStation", "name": "Karlsruhe Hbf",
                "address": {"@type": "PostalAddress", "addressCountry": "DE"}},
            "arrivalStation": {"@type": "TrainStation", "name": "Paris Est",
                "address": {"@type": "PostalAddress", "addressCountry": "FR"}},
            "departureTime": {"@type": "QDateTime", "@value": "2026-12-06T12:08:00+01:00", "timezone": "Europe/Berlin"},
            "arrivalTime": {"@type": "QDateTime", "@value": "2026-12-06T14:51:00+01:00", "timezone": "Europe/Paris"}
        }
    }]);
    legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0)
}

fn sncf() -> Run {
    Run {
        trip_id: "20261206_11:01_fr-horaires-sncf_FR:ServiceJourney::SN9590FERRE_12844145".into(),
        stop_id: "fr-horaires-sncf_FR::LMO:a2602f30-337a-11e9-b154-294c36c22c4f:".into(),
    }
}

#[test]
fn a_runs_feed_says_its_country() {
    assert_eq!(
        feed_country("20261206_11:01_de-DELFI_3501172868"),
        Some("de")
    );
    assert_eq!(feed_country(&sncf().trip_id), Some("fr"));
    assert_eq!(feed_country("nonsense"), None);
}

#[test]
fn a_train_is_its_number_whether_or_not_the_feed_names_its_kind() {
    // DB's feed lists "ICE 9590"; the booking's number is "9590". A longer
    // number ending in the same digits is another train.
    let one = |name: &str| {
        json!({"stopTimes": [{"tripShortName": name, "tripId": "20261206_11:01_de-DELFI_1",
        "realTime": false, "place": {"scheduledDeparture": "2026-12-06T11:08:00Z", "stopId": "x"}}]})
    };
    let booked = utc("2026-12-06T11:08:00Z");
    let found = |name: &str| {
        travel::status::transitous::pick(&one(name), Train::Number("9590"), booked).is_some()
    };
    assert!(found("ICE 9590"));
    assert!(found("9590"));
    assert!(!found("ICE 19590"));
    assert!(!found("ICE 959"));
}

#[test]
fn the_boarding_countrys_run_is_found_at_the_station() {
    let leg = ice();
    let local = pick_local(
        &json(STOPTIMES),
        Train::Number("9590"),
        utc("2026-12-06T11:08:00Z"),
        leg.from.as_ref().unwrap(),
    )
    .expect("DB's copy is listed at Karlsruhe");
    assert_eq!(local.trip_id, "20261206_11:01_de-DELFI_3501172868");
    assert_eq!(local.stop_id, "de-DELFI_de:08212:90:2:2");
}

#[test]
fn the_departure_is_db_s_measured_one_and_the_arrival_sncf_s() {
    let leg = ice();
    let now = utc("2026-12-06T10:07:00Z");
    let main = read(&json(SNCF), &sncf(), &leg, now).unwrap();
    // SNCF's own reading: the flat half hour.
    assert_eq!(
        main.departure.as_ref().unwrap().expected,
        Some(utc("2026-12-06T11:38:00Z"))
    );
    assert_eq!(
        main.arrival.as_ref().unwrap().expected,
        Some(utc("2026-12-06T14:21:00Z"))
    );

    let delfi = Run {
        trip_id: "20261206_11:01_de-DELFI_3501172868".into(),
        stop_id: "de-DELFI_de:08212:90:2:2".into(),
    };
    let local = read(&json(DELFI), &delfi, &leg, now).unwrap();
    // DB's copy ends at Strasbourg: no Paris arrival of its own.
    assert_eq!(local.arrival, None);

    let both = combine(main, Some(local));
    let dep = both.departure.unwrap();
    assert_eq!(dep.scheduled, utc("2026-12-06T11:08:00Z"));
    assert_eq!(dep.expected, Some(utc("2026-12-06T11:25:00Z")));
    assert_eq!(dep.track.as_deref(), Some("2"));
    assert_eq!(
        both.arrival.unwrap().expected,
        Some(utc("2026-12-06T14:21:00Z"))
    );
    assert!(both.real_time);
}

#[test]
fn without_a_boarding_run_the_main_run_stands() {
    let leg = ice();
    let now = utc("2026-12-06T10:07:00Z");
    let main = read(&json(SNCF), &sncf(), &leg, now).unwrap();
    assert_eq!(combine(main.clone(), None), main);
}

#[test]
fn only_a_delay_over_an_hour_moves_the_leave_plan() {
    let mut leg = ice();
    let now = utc("2026-12-06T10:07:00Z");
    let mut status = read(&json(SNCF), &sncf(), &leg, now).unwrap();
    leg.status = Some(status.clone());
    // Thirty minutes late: the plan stays on the booked time.
    assert_eq!(travel::leave::delay_moves(&leg), chrono::Duration::zero());
    // Seventy: it moves with the train.
    status.departure.as_mut().unwrap().expected = Some(utc("2026-12-06T12:18:00Z"));
    leg.status = Some(status);
    assert_eq!(
        travel::leave::delay_moves(&leg),
        chrono::Duration::minutes(70)
    );
}
