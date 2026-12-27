//! SWISS's emails, read where kitinerary reads nothing.
//!
//! - The booking confirmation, "Thank you for booking with us | From Geneva to
//!   Rome on 7 March 2030" (`booking@information.swiss.com`), carries a
//!   calendar file for each flight, with the reference, the flight number and
//!   both ends in its description. Without it a flight is known only from its
//!   boarding pass: on the day, and with no times.
//! - The delay notice, "Delay of your flight to Rome"
//!   (`flight.change@information.swiss.com`), names the flight and gives each
//!   time, the old and the new, after its label.
//!
//! An airport's own clock comes with its zone where its country has one alone;
//! elsewhere as the wall time and the offset the calendar file fixes.
//!
//! ⚠ **Every field is checked, and one that does not read gives nothing.**

use chrono::{
    DateTime, Duration, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, Offset, SecondsFormat,
    TimeZone,
};
use chrono_tz::Tz;
use serde_json::{Value, json};

use crate::eurostar::{ADVICE, STATUS};
use crate::html::lines;
use crate::{airports, stations};

/// Changes when what this reads changes, so stored messages are read again.
pub const VERSION: &str = "travel-swiss 1";

/// Who the flights are booked with, whoever flies them.
pub const AIRLINE: &str = "SWISS";

/// Shown as the source of a status one of its emails gave.
const SOURCE: &str = "SWISS email";

const BOOKED: &str = "Thank you for booking with us";
const DELAYED: &str = "Delay of your flight";

/// Whether this message is one this module reads.
pub fn applies(sender: &str, subject: &str) -> bool {
    let subject = subject.trim_start();
    sender
        .to_ascii_lowercase()
        .contains("@information.swiss.com")
        && (subject.starts_with(BOOKED) || subject.starts_with(DELAYED))
}

/// What a message from SWISS says, by its subject: the flights booked, from
/// its calendar files, or one flight's delay.
pub fn read_message(subject: &str, html: &str, calendars: &[String]) -> Option<Vec<Value>> {
    if subject.trim_start().starts_with(DELAYED) {
        return read_delay(html).map(|d| vec![d]);
    }
    let flights = calendars.iter().map(|c| read_flight(c));
    flights
        .collect::<Option<Vec<_>>>()
        .filter(|all| !all.is_empty())
}

/// The zone of an airport's clock, where its country has one alone.
fn zone(code: &str) -> Option<Tz> {
    stations::zone(airports::by_code(code)?.country)
}

/// A flight as kitinerary writes one.
fn flight(number: &str, from: &str, to: &str) -> Option<Value> {
    // "LX 1234", "LX1234": who flies it by two characters, then its number.
    let (carrier, digits) = number.split_at_checked(2)?;
    let digits = digits.trim_start();
    let code = |c: &str| c.len() == 3 && c.chars().all(|c| c.is_ascii_uppercase());
    let checked = carrier.chars().all(|c| c.is_ascii_alphanumeric())
        && !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && code(from)
        && code(to);
    checked.then(|| {
        json!({
            "@type": "Flight",
            "flightNumber": digits.trim_start_matches('0'),
            "airline": {"@type": "Airline", "iataCode": carrier, "name": AIRLINE},
            "departureAirport": {"@type": "Airport", "iataCode": from},
            "arrivalAirport": {"@type": "Airport", "iataCode": to},
        })
    })
}

fn reservation(reference: &str, flight: &Value) -> Option<Value> {
    let checked = reference.len() == 6 && reference.chars().all(|c| c.is_ascii_alphanumeric());
    checked.then(|| {
        json!({
            "@context": "http://schema.org",
            "@type": "FlightReservation",
            "reservationNumber": reference,
            "reservationFor": flight,
        })
    })
}

fn moment(at: DateTime<FixedOffset>, zone: Option<Tz>) -> Value {
    let mut moment = json!({
        "@type": "QDateTime",
        "@value": at.to_rfc3339_opts(SecondsFormat::Secs, false),
    });
    if let Some(zone) = zone {
        moment["timezone"] = zone.name().into();
    }
    moment
}

/// One flight, from its calendar file.
fn read_flight(calendar: &str) -> Option<Value> {
    // A long line goes on in the next one, after a space.
    let calendar = calendar.replace("\r\n", "\n").replace("\n ", "");
    let property = |name: &str| {
        let after = |l: &str| l.strip_prefix(name)?.strip_prefix(':').map(str::to_string);
        calendar.lines().find_map(after)
    };
    // "Booking reference: …", "Flight number: …", then both ends: each its
    // date, its time, and "From" or "At".
    let description = property("DESCRIPTION")?;
    let fields: Vec<(&str, &str)> = description
        .split("\\n")
        .filter_map(|l| l.split_once(": "))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    let field = |name: &str| fields.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);
    let times: Vec<&str> = fields
        .iter()
        .filter(|(k, _)| *k == "Time")
        .map(|(_, v)| *v)
        .collect();
    let [leaves, lands] = times[..] else {
        return None;
    };
    let (from, to) = (code(field("From")?)?, code(field("At")?)?);
    let mut flight = flight(field("Flight number")?, from, to)?;
    let day = field("Departure - Date")?;
    flight["departureTime"] = told_twice(day, leaves, &property("DTSTART")?, zone(from))?;
    flight["arrivalTime"] = told_twice(field("Date")?, lands, &property("DTEND")?, zone(to))?;
    reservation(field("Booking reference")?, &flight)
}

/// "Geneva (GVA)" → "GVA".
fn code(airport: &str) -> Option<&str> {
    Some(airport.strip_suffix(')')?.rsplit_once('(')?.1)
}

/// A moment the calendar file gives as a wall time and as an instant; none
/// when the two are at odds.
fn told_twice(date: &str, time: &str, instant: &str, zone: Option<Tz>) -> Option<Value> {
    let time = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    let wall = NaiveDate::parse_from_str(date, "%d %b %Y")
        .ok()?
        .and_time(time);
    let utc = NaiveDateTime::parse_from_str(instant, "%Y%m%dT%H%M%SZ").ok()?;
    let offset = FixedOffset::east_opt(i32::try_from((wall - utc).num_seconds()).ok()?)?;
    if zone.is_some_and(|z| z.offset_from_utc_datetime(&utc).fix() != offset) {
        return None;
    }
    Some(moment(offset.from_utc_datetime(&utc), zone))
}

/// A flight's delay: its new times, as the airports' clocks will show them.
fn read_delay(html: &str) -> Option<Value> {
    let lines = lines(html);
    // For a reader of the screen aloud, each value stands behind its label.
    let labelled = |label: &str| -> Vec<&str> {
        lines
            .iter()
            .filter_map(|l| l.strip_prefix(label))
            .map(str::trim)
            .collect()
    };
    let only = |label: &str| labelled(label).first().copied();
    let reference = lines.iter().skip_while(|l| *l != "Booking code:").nth(1)?;
    let (from, to) = (only("Departure IATA Code ")?, only("Arrival IATA Code ")?);
    let mut flight = flight(only("Flight number ")?, from, to)?;
    let day = NaiveDate::parse_from_str(only("Departure Date ")?, "%d %B %Y").ok()?;
    flight["departureDay"] = day.format("%Y-%m-%d").to_string().into();

    // The old time, then the new; alone, it has not moved.
    let times = |label: &str| -> Option<(NaiveTime, Option<NaiveTime>)> {
        let clock = |t: &&str| NaiveTime::parse_from_str(t, "%H:%M").ok();
        match labelled(label)[..] {
            [old] => Some((clock(&old)?, None)),
            [old, new] => Some((clock(&old)?, Some(clock(&new)?))),
            _ => None,
        }
    };
    let (leaves, leaves_now) = times("Departure Time ")?;
    let (lands, lands_now) = times("Arrival Time ")?;
    // By the clocks there, one earlier than it left is the next day's.
    let booked = day.and_time(leaves);
    let next_after = |t: NaiveTime, from: NaiveDateTime| {
        let same = from.date().and_time(t);
        if same < from {
            same + Duration::days(1)
        } else {
            same
        }
    };
    let landing = next_after(lands, booked);
    let mut status = json!({"source": SOURCE});
    if let Some(t) = leaves_now {
        status["departs"] = at_airport(next_after(t, booked), from)?;
    }
    if let Some(t) = lands_now {
        status["arrives"] = at_airport(next_after(t, landing), to)?;
    }
    (leaves_now.is_some() || lands_now.is_some()).then_some(())?;
    let mut note = reservation(reference, &flight)?;
    note[ADVICE] = true.into();
    note[STATUS] = status;
    Some(note)
}

/// A wall time at an airport whose zone is known.
fn at_airport(wall: NaiveDateTime, code: &str) -> Option<Value> {
    let zone = zone(code)?;
    let at = zone.from_local_datetime(&wall).single()?;
    Some(moment(at.fixed_offset(), Some(zone)))
}

/// The calendar files among a message's attachments.
pub fn calendars(msg: &mail_parser::Message<'_>) -> Vec<String> {
    msg.attachments()
        .filter(|p| {
            p.is_content_type("text", "x-vcalendar") || p.is_content_type("text", "calendar")
        })
        .map(|p| String::from_utf8_lossy(&p.decoded()).into_owned())
        .collect()
}
