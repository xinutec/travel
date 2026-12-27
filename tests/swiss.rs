//! SWISS's emails: the flights a booking confirmation carries as calendar
//! files, and the delay of one. The files and the HTML keep the real emails'
//! order and labels; references, flights and days are invented.

use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};
use travel::itinerary::{Kind, Leg, legs_issued, merge};
use travel::swiss::{applies, read_message};

const BOOKED: &str = "Thank you for booking with us | From Geneva to Rome on 7 March 2030";
const DELAYED: &str = "Delay of your flight to Rome";

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// One end of a flight: its airport, day, wall time, and the instant.
type End<'a> = (&'a str, &'a str, &'a str, &'a str);

/// The calendar file of one flight, as SWISS writes it.
fn calendar(number: &str, (from, day, leaves, starts): End, (to, on, lands, ends): End) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nMETHOD:PUBLISH\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n\
         UID:1-1000000001@reservation.swiss.com\r\nDTSTAMP:20300201T091338Z\r\n\
         DTSTART:{starts}\r\nDTEND:{ends}\r\nSUMMARY:Your flight\r\n\
         DESCRIPTION:Booking reference: TESTLX  \\n \\n Operated by: Example Airways on behalf of \
         SWISS \\n Flight number: {number} \\n Total travel time: 1h 30m \\n\\n Departure - Date: \
         {day} \\n Time: {leaves} \\n From: {from} \\n Terminal: 1 \\n\\n Arrival \\n Date: {on} \\n \
         Time: {lands} \\n At: {to} \\n Terminal: Please see Check-in \r\n Area \\n\\n All times \
         noted are local times.\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

fn out() -> String {
    calendar(
        "LX 9999",
        ("Geneva (GVA)", "07 Mar 2030", "12:10", "20300307T111000Z"),
        (
            "Rome Fiumicino (FCO)",
            "07 Mar 2030",
            "13:40",
            "20300307T124000Z",
        ),
    )
}

fn back() -> String {
    calendar(
        "LX 9998",
        (
            "Rome Fiumicino (FCO)",
            "10 Mar 2030",
            "18:05",
            "20300310T170500Z",
        ),
        ("Geneva (GVA)", "10 Mar 2030", "19:40", "20300310T184000Z"),
    )
}

/// The legs of messages, each given as what was read and when it came.
fn itinerary(messages: &[(Vec<Value>, DateTime<Utc>)]) -> Vec<Leg> {
    let all = messages.iter().enumerate().flat_map(|(n, (found, at))| {
        let id = travel::ids::SourceMessageId(n as u64 + 1);
        legs_issued(&json!(found).to_string(), id, *at).unwrap()
    });
    merge(all.collect())
}

fn booking(calendars: &[String]) -> Option<Vec<Value>> {
    read_message(BOOKED, "<html><body>Thank you</body></html>", calendars)
}

fn booked_at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2030, 2, 1, 9, 0, 0).unwrap()
}

#[test]
fn a_booking_is_its_flights_with_their_times() {
    let legs = itinerary(&[(booking(&[out(), back()]).unwrap(), booked_at())]);
    assert_eq!(legs.len(), 2);
    let l = &legs[0];
    assert_eq!((l.kind, l.name.as_deref()), (Kind::Flight, Some("LX 9999")));
    assert_eq!(l.provider.as_deref(), Some("SWISS"));
    assert_eq!(l.reference.as_deref(), Some("TESTLX"));
    let name = |p: &Option<travel::itinerary::Place>| p.as_ref().unwrap().name.clone();
    assert_eq!(
        (name(&l.from), name(&l.to)),
        (
            "Geneva Airport".into(),
            "Rome–Fiumicino Leonardo da Vinci".into()
        )
    );
    assert_eq!(l.starts.local.as_deref(), Some("2030-03-07T12:10"));
    assert_eq!(l.starts.zone.as_deref(), Some("Europe/Zurich"));
    assert_eq!(l.starts.utc, Some(utc("2030-03-07T11:10:00Z")));
    assert_eq!(l.ends.utc, Some(utc("2030-03-07T12:40:00Z")));
    assert_eq!(legs[1].name.as_deref(), Some("LX 9998"));
}

#[test]
fn where_a_country_has_many_zones_the_wall_time_stands() {
    let far = calendar(
        "LX 9997",
        ("Zurich (ZRH)", "07 Mar 2030", "13:00", "20300307T120000Z"),
        ("New York (JFK)", "07 Mar 2030", "16:05", "20300307T210500Z"),
    );
    let l = itinerary(&[(booking(&[far]).unwrap(), booked_at())]).remove(0);
    assert_eq!(l.ends.local.as_deref(), Some("2030-03-07T16:05"));
    assert_eq!(l.ends.zone, None);
    assert_eq!(l.ends.utc, Some(utc("2030-03-07T21:05:00Z")));
}

#[test]
fn one_field_that_does_not_read_gives_nothing() {
    let without = |from: &str, to: &str| {
        let changed = out().replace(from, to);
        assert_ne!(changed, out(), "{from}");
        booking(&[changed, back()])
    };
    // The wall time and the instant at odds: one of them is wrong.
    assert_eq!(without("Time: 12:10", "Time: 13:10"), None);
    assert_eq!(without("DTSTART:", "DTSTART;TZID=Rome:"), None);
    assert_eq!(without("(GVA)", ""), None);
    assert_eq!(without("LX 9999", "LX"), None);
    assert_eq!(without("TESTLX", "see your account"), None);
    // No calendar file, and nothing is known.
    assert_eq!(booking(&[]), None);
}

/// What kitinerary reads off a boarding pass: the day, no time, and the code.
fn pass() -> Vec<Value> {
    vec![json!({
        "@type": "FlightReservation",
        "reservationNumber": "TESTLX",
        "reservedTicket": {"@type": "Ticket", "ticketToken": "aztecCode:M1TEST",
            "ticketedSeat": {"@type": "Seat", "seatNumber": "14C"}},
        "reservationFor": {"@type": "Flight", "flightNumber": "9999",
            "airline": {"@type": "Airline", "iataCode": "LX"},
            "departureDay": "2030-03-07",
            "departureAirport": {"@type": "Airport", "iataCode": "GVA"},
            "arrivalAirport": {"@type": "Airport", "iataCode": "FCO"}}
    })]
}

#[test]
fn the_boarding_pass_joins_the_flight_booked() {
    let on_the_day = utc("2030-03-07T07:00:00Z");
    let legs = itinerary(&[
        (booking(&[out(), back()]).unwrap(), booked_at()),
        (pass(), on_the_day),
    ]);
    assert_eq!(legs.len(), 2);
    assert_eq!(legs[0].seat.as_deref(), Some("Seat 14C"));
    assert_eq!(legs[0].tickets.len(), 1);
    assert_eq!(legs[0].starts.utc, Some(utc("2030-03-07T11:10:00Z")));
}

/// The delay notice, in the real one's order: each value, then its label and
/// itself for a reader of the screen aloud.
fn delay(leaves: &[&str], lands: &[&str]) -> String {
    let end = |label: &str, t: Option<&&str>| {
        t.map_or(String::new(), |t| {
            format!("<td>{t}</td><td>{label} Time {t}</td>")
        })
    };
    let times = |i: usize| {
        format!(
            "<tr>{}{}</tr>",
            end("Departure", leaves.get(i)),
            end("Arrival", lands.get(i))
        )
    };
    format!(
        "<html><body><p>Booking code:</p><p>TESTLX</p><p>Your flight is delayed</p>\
         <p>Your SWISS flight LX9999 from Geneva to Rome</p><td>7 March 2030</td>\
         <td>Departure Date 7 March 2030</td><td>LX9999</td><td>Flight number LX9999</td>\
         <td>GVA</td><td>Departure IATA Code GVA</td><td>FCO</td><td>Arrival IATA Code FCO</td>\
         <td>Old time</td>{}<td>New time</td>{}<p>Boarding</p></body></html>",
        times(0),
        times(1)
    )
}

/// The flight out as booked, and as a delay notice then has it.
fn delayed(html: &str) -> Leg {
    let note = read_message(DELAYED, html, &[]).unwrap();
    let told_at = utc("2030-03-07T09:30:00Z");
    let mut legs = itinerary(&[
        (booking(&[out(), back()]).unwrap(), booked_at()),
        (note, told_at),
    ]);
    assert_eq!(legs.len(), 2, "a notice is no flight of its own");
    legs.remove(0)
}

#[test]
fn a_delay_moves_the_flight_it_names() {
    let l = delayed(&delay(&["12:10", "12:55"], &["13:40", "14:20"]));
    let s = l.status.unwrap();
    assert_eq!(s.source, "SWISS email");
    let (dep, arr) = (s.departure.unwrap(), s.arrival.unwrap());
    assert_eq!(dep.scheduled, utc("2030-03-07T11:10:00Z"));
    assert_eq!(dep.expected, Some(utc("2030-03-07T11:55:00Z")));
    assert_eq!(arr.expected, Some(utc("2030-03-07T13:20:00Z")));
    assert_eq!(
        l.starts.utc,
        Some(utc("2030-03-07T11:10:00Z")),
        "booked stays"
    );
}

#[test]
fn a_delay_past_midnight_is_the_next_day() {
    let l = delayed(&delay(&["12:10", "00:05"], &["13:40", "01:30"]));
    let s = l.status.unwrap();
    assert_eq!(
        s.departure.unwrap().expected,
        Some(utc("2030-03-07T23:05:00Z"))
    );
    assert_eq!(
        s.arrival.unwrap().expected,
        Some(utc("2030-03-08T00:30:00Z"))
    );
}

#[test]
fn a_notice_with_no_new_time_or_none_that_reads_says_nothing() {
    let read = |html: &str| read_message(DELAYED, html, &[]);
    assert_eq!(read(&delay(&["12:10"], &["13:40"])), None);
    let moved = delay(&["12:10", "12:55"], &["13:40", "14:20"]);
    assert!(read(&moved).is_some());
    for (from, to) in [
        ("Departure Time 12:55", "Departure Time soon"),
        ("Departure Date 7 March 2030", "Departure Date today"),
        ("Departure IATA Code GVA", "Departure IATA Code Geneva"),
        ("Booking code:", "Hello:"),
    ] {
        assert_eq!(read(&moved.replace(from, to)), None, "{from}");
    }
}

#[test]
fn only_its_bookings_and_delays_are_read() {
    let from = "SWISS <booking@information.swiss.com>";
    assert!(applies(from, BOOKED));
    assert!(applies("<flight.change@information.swiss.com>", DELAYED));
    assert!(!applies(
        from,
        "Your flight is ready for check-in | From Geneva to Rome"
    ));
    assert!(!applies("<news@newsletter.swiss.com>", BOOKED));
}
