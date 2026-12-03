//! SNCF Connect's emails, read where kitinerary reads nothing.
//!
//! Two of them say what is booked, in English:
//!
//! - the booking confirmation, "Your trip Paris Montparnasse - Testville,
//!   outbound on Thursday, 7 March 2030" (`noreply@connect.sncf`): the
//!   stations, the departure ("Outbound: Thursday, 7 March 2030 at 12:11"),
//!   the reference, and for some trains the train ("OUIGO", "7681");
//! - the reminder a few days before, "Your trip to Testville on Thursday 7th
//!   March" (`…@mail.sncf-connect.com`): each leg as departure time, station,
//!   arrival time, station, train number, then coach, seat and reference.
//!
//! Times are wall times at each station. A station named certainly in the
//! station table (`stations::find`) gives its zone and its place; another keeps
//! its wall time without a zone, as the itinerary's rule says.
//!
//! ⚠ **Every field is checked, and one that does not read gives nothing.**

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde_json::{Value, json};

use crate::html::lines;
use crate::stations;

/// Changes when what this reads changes, so stored messages are read again.
pub const VERSION: &str = "travel-sncf 1";

/// Whether this message is one this module reads.
pub fn applies(sender: &str, subject: &str) -> bool {
    let from = sender.to_ascii_lowercase();
    let s = subject.trim_start();
    (from.contains("@connect.sncf") && s.starts_with("Your trip ") && s.contains(", outbound on "))
        || (from.contains("@mail.sncf-connect.com") && s.starts_with("Your trip to "))
}

/// What a message from SNCF Connect says, by its subject.
pub fn read_message(subject: &str, html: &str) -> Option<Vec<Value>> {
    let lines = lines(html);
    if subject.contains(", outbound on ") {
        read_confirmation(&lines)
    } else {
        read_reminder(&lines)
    }
}

/// A station as kitinerary writes one: with its code when it is certain.
fn station(name: &str) -> Value {
    match stations::find(name) {
        Some(code) => json!({
            "@type": "TrainStation",
            "name": name,
            "identifier": format!("benerail:{code}"),
        }),
        None => json!({"@type": "TrainStation", "name": name}),
    }
}

/// A wall time at a station: with its zone when the station is certain.
fn moment(at: NaiveDateTime, station: &str) -> Option<Value> {
    match stations::find(station).and_then(stations::zone) {
        Some(tz) => {
            let dt = tz.from_local_datetime(&at).single()?;
            Some(json!({"@type": "QDateTime", "@value": dt.to_rfc3339(), "timezone": tz.name()}))
        }
        None => Some(Value::String(at.format("%Y-%m-%dT%H:%M:%S").to_string())),
    }
}

fn time(line: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(line, "%H:%M").ok()
}

fn reference(line: &str) -> Option<&str> {
    let r = line.trim();
    (r.len() >= 5 && r.chars().all(|c| c.is_ascii_alphanumeric())).then_some(r)
}

/// The line after the first that is `label`.
fn after<'a>(lines: &'a [String], label: &str) -> Option<&'a str> {
    let at = lines.iter().position(|l| l == label)?;
    lines.get(at + 1).map(String::as_str)
}

/// "Outbound: Thursday, 7 March 2030 at 12:11".
fn departs(line: &str, label: &str) -> Option<NaiveDateTime> {
    let rest = line.strip_prefix(label)?.trim();
    let (_, rest) = rest.split_once(", ")?;
    NaiveDateTime::parse_from_str(rest, "%e %B %Y at %H:%M").ok()
}

/// The confirmation: stations, departure, reference, and the train when named.
fn read_confirmation(lines: &[String]) -> Option<Vec<Value>> {
    let at = lines.iter().position(|l| l == "Your journey")?;
    let from = lines.get(at + 1)?;
    let to = lines.get(at + 2)?;
    let when = lines.iter().find_map(|l| departs(l, "Outbound:"))?;
    let reference = reference(after(lines, "Reference")?)?;
    // "OUTBOUND", the operator, the number: given for some trains only.
    let train = lines.iter().position(|l| l == "OUTBOUND").and_then(|i| {
        let (op, n) = (lines.get(i + 1)?, lines.get(i + 2)?);
        (n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty()).then(|| format!("{op} {n}"))
    });
    let mut trip = json!({
        "@type": "TrainTrip",
        "departureStation": station(from),
        "arrivalStation": station(to),
        "departureTime": moment(when, from)?,
    });
    if let Some(t) = train {
        trip["trainNumber"] = json!(t);
    }
    Some(vec![json!({
        "@context": "http://schema.org",
        "@type": "TrainReservation",
        "reservationNumber": reference,
        "reservationFor": trip,
    })])
}

/// "On 07/03/2030 at 09:33": the day the trip starts, and where it is said.
fn day(lines: &[String]) -> Option<(usize, NaiveDate)> {
    lines.iter().enumerate().find_map(|(i, l)| {
        let rest = l.strip_prefix("On ")?;
        let (d, _) = rest.split_once(" at ")?;
        Some((i, NaiveDate::parse_from_str(d, "%d/%m/%Y").ok()?))
    })
}

/// The reminder: each leg as time, station, time, station, train number.
fn read_reminder(all: &[String]) -> Option<Vec<Value>> {
    let (start, day) = day(all)?;
    let end = all.iter().position(|l| l == "Reference:")?;
    let reference = reference(all.get(end + 1)?)?;
    // The legs are between the day and the reference; times further down are
    // the email's other content.
    let lines = all.get(start + 1..end)?;
    let coach = after(lines, "Coach");
    let seat = after(lines, "Seat(s)");
    let mut legs = Vec::new();
    let mut i = 0;
    while i + 4 < lines.len() {
        let (Some(dep), Some(arr)) = (time(&lines[i]), time(&lines[i + 2])) else {
            i += 1;
            continue;
        };
        let (from, to, number) = (&lines[i + 1], &lines[i + 3], &lines[i + 4]);
        if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        // A leg that arrives before it leaves arrives the next day.
        let arrives = if arr < dep { day.succ_opt()? } else { day };
        let mut ticket = json!({"@type": "Ticket"});
        if let (Some(c), Some(s)) = (coach, seat) {
            ticket["ticketedSeat"] = json!({"@type": "Seat", "seatSection": c, "seatNumber": s});
        }
        legs.push(json!({
            "@context": "http://schema.org",
            "@type": "TrainReservation",
            "reservationNumber": reference,
            "reservationFor": {
                "@type": "TrainTrip",
                "trainNumber": number,
                "departureStation": station(from),
                "arrivalStation": station(to),
                "departureTime": moment(day.and_time(dep), from)?,
                "arrivalTime": moment(arrives.and_time(arr), to)?,
            },
            "reservedTicket": ticket,
        }));
        i += 5;
    }
    (!legs.is_empty()).then_some(legs)
}
