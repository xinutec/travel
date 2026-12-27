//! When to be at the station: the operator's own advice first, then its
//! general rule, else the departure.

use chrono::{DateTime, Utc};
use serde_json::json;
use travel::be_there::{Source, be_there};
use travel::itinerary::{Leg, When, legs};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// A Eurostar from London at 11:31 (winter, so 11:31Z).
fn eurostar() -> Leg {
    let one = json!([{
        "@type": "TrainReservation",
        "reservationNumber": "TESTBT",
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "Eurostar 9999",
            "provider": {"@type": "Organization", "name": "Eurostar"},
            "departureStation": {"@type": "TrainStation", "name": "London St Pancras Int'l"},
            "arrivalStation": {"@type": "TrainStation", "name": "Paris Gare du Nord"},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T11:31:00+00:00", "timezone": "Europe/London"},
            "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-07T14:51:00+01:00", "timezone": "Europe/Paris"}
        }
    }]);
    let leg = legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0);
    assert_eq!(leg.provider.as_deref(), Some("Eurostar"));
    assert_eq!(leg.starts.zone.as_deref(), Some("Europe/London"));
    leg
}

fn advice(local: &str) -> When {
    When {
        local: Some(local.into()),
        zone: Some("Europe/London".into()),
        utc: None,
    }
}

#[test]
fn the_operators_own_advice_for_the_trip_comes_first() {
    let leg = Leg {
        arrive_by: advice("2030-03-07T10:20"),
        ..eurostar()
    };
    let b = be_there(&leg).unwrap();
    assert_eq!(b.source, Source::Operator);
    assert_eq!(b.utc, utc("2030-03-07T10:20:00Z"));
    assert_eq!(b.says, None);
}

#[test]
fn advice_without_an_offset_is_read_in_the_departures() {
    // Summer: London is UTC+1, so 09:20 there is 08:20 UTC.
    let mut leg = eurostar();
    leg.starts = When {
        local: Some("2030-07-07T10:31".into()),
        zone: Some("Europe/London".into()),
        utc: Some(utc("2030-07-07T09:31:00Z")),
    };
    leg.arrive_by = advice("2030-07-07T09:20");
    assert_eq!(be_there(&leg).unwrap().utc, utc("2030-07-07T08:20:00Z"));
}

#[test]
fn the_operators_general_rule_is_next_and_says_so() {
    let b = be_there(&eurostar()).unwrap();
    assert_eq!(b.source, Source::Rule);
    assert_eq!(b.utc, utc("2030-03-07T10:16:00Z"));
    assert_eq!(b.says.as_deref(), Some("Eurostar’s usual from London"));
    // The gates close half an hour before, as Eurostar's check-in page says.
    assert_eq!(b.gates, Some(utc("2030-03-07T11:01:00Z")));
}

#[test]
fn a_premier_fare_is_asked_less_as_eurostar_does() {
    let leg = Leg {
        ticket: Some("Eurostar Premier".into()),
        ..eurostar()
    };
    let b = be_there(&leg).unwrap();
    assert_eq!(b.utc, utc("2030-03-07T11:01:00Z"));
    // Premier's gates close a quarter of an hour before.
    assert_eq!(b.gates, Some(utc("2030-03-07T11:16:00Z")));
}

#[test]
fn without_advice_or_a_rule_it_is_the_departure() {
    let leg = Leg {
        provider: Some("SNCF".into()),
        ..eurostar()
    };
    let b = be_there(&leg).unwrap();
    assert_eq!(b.source, Source::Departure);
    assert_eq!(b.utc, utc("2030-03-07T11:31:00Z"));
    assert_eq!(b.gates, None);
}

#[test]
fn without_a_booked_instant_there_is_nothing_to_say() {
    let mut leg = eurostar();
    leg.starts.utc = None;
    assert_eq!(be_there(&leg), None);
}

/// A SWISS flight from Geneva at 12:10 there (11:10Z).
fn swiss(to: &str) -> Leg {
    let one = json!([{
        "@type": "FlightReservation",
        "reservationNumber": "TESTLX",
        "reservationFor": {
            "@type": "Flight",
            "flightNumber": "9999",
            "airline": {"@type": "Airline", "iataCode": "LX", "name": "SWISS"},
            "departureAirport": {"@type": "Airport", "iataCode": "GVA"},
            "arrivalAirport": {"@type": "Airport", "iataCode": to},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T12:10:00+01:00", "timezone": "Europe/Zurich"}
        }
    }]);
    legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0)
}

#[test]
fn a_flight_is_two_hours_or_three_by_how_far_it_goes() {
    let says = |to: &str| {
        let b = be_there(&swiss(to)).unwrap();
        // Whichever it is, its gate closes a quarter of an hour before.
        assert_eq!(b.gates, Some(utc("2030-03-07T10:55:00Z")), "{to}");
        (b.utc, b.says.unwrap())
    };
    let short = (
        utc("2030-03-07T09:10:00Z"),
        "SWISS’s usual for a short flight".to_string(),
    );
    let long = (
        utc("2030-03-07T08:10:00Z"),
        "SWISS’s usual for a long flight".to_string(),
    );
    for (to, usual) in [
        ("FCO", &short),
        ("CAI", &short),
        ("DXB", &long),
        ("JFK", &long),
    ] {
        assert_eq!(&says(to), usual, "{to}");
    }
}
