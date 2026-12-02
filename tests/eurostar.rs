//! Eurostar's confirmation emails, read where kitinerary reads nothing. The
//! fixture keeps the real emails' order of values; its contents are invented.

use chrono::{TimeZone, Utc};
use travel::eurostar::{applies, read};
use travel::itinerary::{legs, legs_issued, merge};

const RETURN: &str = include_str!("fixtures/eurostar_return.html");

fn as_legs(html: &str) -> Vec<travel::itinerary::Leg> {
    let found = read(html).expect("read");
    legs(&serde_json::to_string(&found).unwrap(), 1).unwrap()
}

#[test]
fn a_return_booking_is_two_legs_with_their_zones_seats_and_class() {
    let l = as_legs(RETURN);
    assert_eq!(l.len(), 2);

    assert_eq!(l[0].reference.as_deref(), Some("TESTZZ"));
    assert_eq!(l[0].provider.as_deref(), Some("Eurostar"));
    assert_eq!(l[0].from.as_ref().unwrap().name, "London St Pancras Int'l");
    assert_eq!(l[0].to.as_ref().unwrap().name, "Brussels-Midi");
    assert_eq!(l[0].starts.local.as_deref(), Some("2030-03-07T08:01"));
    assert_eq!(l[0].starts.zone.as_deref(), Some("Europe/London"));
    assert_eq!(l[0].ends.local.as_deref(), Some("2030-03-07T11:05"));
    assert_eq!(l[0].ends.zone.as_deref(), Some("Europe/Brussels"));
    assert_eq!(l[0].seat.as_deref(), Some("Coach 3, seat 41"));
    assert_eq!(l[0].ticket.as_deref(), Some("Eurostar Standard"));

    assert_eq!(l[1].starts.local.as_deref(), Some("2030-03-10T18:52"));
    assert_eq!(l[1].seat.as_deref(), Some("Coach 11, seat 22"));
    assert_eq!(l[1].ticket.as_deref(), Some("Eurostar Plus"));
}

#[test]
fn a_value_that_does_not_read_gives_nothing_rather_than_a_guess() {
    assert!(read(&RETURN.replace("Sunday, 10 March 2030", "Sunday, 10 Marhc 2030")).is_none());
    assert!(read(&RETURN.replace("18:52", "6:52pm")).is_none());
    assert!(read(&RETURN.replace("Coach 11 - Seat 22", "Seat to be assigned")).is_none());
    assert!(read("<p>Your journey is coming up</p>").is_none());
}

#[test]
fn a_station_it_does_not_know_keeps_its_wall_time_without_a_zone() {
    let l = as_legs(&RETURN.replace(
        "Brussels-Midi</td><td>London",
        "Somewhere Else</td><td>London",
    ));
    assert_eq!(l[1].from.as_ref().unwrap().name, "Somewhere Else");
    assert_eq!(l[1].starts.local.as_deref(), Some("2030-03-10T18:52"));
    assert_eq!(l[1].starts.zone, None);
}

#[test]
fn only_eurostars_confirmations_are_read() {
    assert!(applies(
        "Eurostar <noreply@eurostar.com>",
        "Booking confirmation | Thursday, 7 March 2030 - Reference: TESTZZ"
    ));
    assert!(applies(
        "Eurostar <noreply@eurostar.com>",
        "Your exchange confirmation | Sunday, 10 March 2030 - Reference: TESTZZ"
    ));
    assert!(!applies(
        "Eurostar <noreply@eurostar.com>",
        "Essential info for your trip to Paris"
    ));
    assert!(!applies("Someone <a@rail.example>", "Booking confirmation"));
}

#[test]
fn an_exchange_replaces_the_trip_it_was_exchanged_from() {
    // The same booking, first for 7 March, then exchanged to 21 March: the
    // first trip must not stay on the itinerary.
    let booked = serde_json::to_string(&read(RETURN).unwrap()).unwrap();
    let exchanged = serde_json::to_string(
        &read(
            &RETURN
                .replace("Thursday, 7 March 2030", "Thursday, 21 March 2030")
                .replace("Sunday, 10 March 2030", "Sunday, 24 March 2030"),
        )
        .unwrap(),
    )
    .unwrap();
    let all = merge(
        legs_issued(
            &booked,
            1,
            Utc.with_ymd_and_hms(2030, 1, 1, 9, 0, 0).unwrap(),
        )
        .unwrap()
        .into_iter()
        .chain(
            legs_issued(
                &exchanged,
                2,
                Utc.with_ymd_and_hms(2030, 2, 1, 9, 0, 0).unwrap(),
            )
            .unwrap(),
        )
        .collect(),
    );
    let days: Vec<_> = all
        .iter()
        .map(|l| l.starts.local.clone().unwrap()[..10].to_string())
        .collect();
    assert_eq!(days, ["2030-03-21", "2030-03-24"]);
}
