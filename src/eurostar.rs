//! Eurostar's own confirmation emails, read where kitinerary reads nothing.
//!
//! kitinerary reads Eurostar's TICKETS (barcode, PDF, Wallet pass), and its
//! emails carry none: the ticket is issued in the dashboard after the API step.
//! What the email does carry, in a fixed order, is the booking:
//!
//! ```text
//! Booking reference: | TESTZZ | Outbound | Eurostar Plus | Thursday, 7 March 2030
//! | London St Pancras Int'l | Brussels-Midi | 08:01 | 11:05 | … | Coach 3 - Seat 41
//! ```
//!
//! "Booking confirmation" and "Your exchange confirmation" share it, and a
//! return adds a second block. The output is the JSON-LD kitinerary would
//! give, so the itinerary reads it like any other.
//!
//! ⚠ **Every field is checked, and one that does not read gives NOTHING** — the
//! message then stays under "Not understood", where a person sees it. A guessed
//! date is worse than a missing one.
//!
//! ⚠ **An email is the whole booking as it now stands**: an exchange restates it.
//! Each reservation carries [`STATEMENT`], and the itinerary drops what older
//! messages said about the same reference.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use chrono_tz::Tz;
use serde_json::{Value, json};

/// Changes when what this reads changes, so stored messages are read again.
pub const VERSION: &str = "travel-eurostar 4";

/// Marks a reservation as part of a complete statement of its booking.
pub const STATEMENT: &str = "x-travel-statement";

/// When the operator asked you to be at the station, on an advice-only
/// reservation from its "Essential info" email.
pub const ARRIVE_BY: &str = "x-travel-arrive-by";

/// Marks a reservation that only advises about a leg read elsewhere; on its
/// own it is no trip.
pub const ADVICE: &str = "x-travel-advice";

/// What the operator said about how a leg is running, on an advice-only
/// reservation from its delay email: `{source, departs, arrives}`, each time
/// as kitinerary writes one.
pub const STATUS: &str = "x-travel-status";

/// Shown as the source of a status read from a delay email.
pub const DELAY_SOURCE: &str = "Eurostar email";

/// Whether this message is one this module reads.
pub fn applies(sender: &str, subject: &str) -> bool {
    let from_eurostar = sender.to_ascii_lowercase().contains("@eurostar.com");
    let s = subject.to_ascii_lowercase();
    from_eurostar
        && (s.starts_with("booking confirmation")
            || s.contains("exchange confirmation")
            || s.starts_with("essential info for your trip")
            || s.contains(" is delayed (ref "))
}

/// What a message from Eurostar says, by its subject: a booking, or the
/// arrival advice for one trip.
pub fn read_message(subject: &str, html: &str) -> Option<Vec<Value>> {
    if subject
        .to_ascii_lowercase()
        .starts_with("essential info for your trip")
    {
        read_essential(subject, html).map(|v| vec![v])
    } else if subject.contains(" is delayed (ref ") {
        read_delay(subject, html).map(|v| vec![v])
    } else {
        read(html)
    }
}

/// "Essential info for your trip to Brussels-Midi on 7 March 2030 –
/// ref TESTZZ", whose body says "Please arrive at London St Pancras Int'l …"
/// and then "Arrive at Eurostar departures at: | 06:46". That time is the
/// operator's own advice for this trip, at that station.
pub fn read_essential(subject: &str, html: &str) -> Option<Value> {
    let rest = subject
        .trim()
        .strip_prefix("Essential info for your trip to ")?;
    let (rest, reference) = rest.rsplit_once(" – ref ")?;
    let (to, date) = rest.rsplit_once(" on ")?;
    let reference = reference.trim();
    if reference.len() < 5 || !reference.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let day = NaiveDate::parse_from_str(date.trim(), "%e %B %Y").ok()?;
    let lines = lines(html);
    let from = lines.iter().find_map(|l| {
        l.strip_prefix("Please arrive at ")?
            .split_once(" at the recommended")
            .map(|(s, _)| s.to_string())
    })?;
    let at = lines
        .iter()
        .position(|l| l == "Arrive at Eurostar departures at:")?;
    let time = NaiveTime::parse_from_str(lines.get(at + 1)?, "%H:%M").ok()?;
    Some(json!({
        "@context": "http://schema.org",
        "@type": "TrainReservation",
        "reservationNumber": reference,
        ADVICE: true,
        ARRIVE_BY: moment(day.and_time(time), &from)?,
        "reservationFor": {
            "@type": "TrainTrip",
            "provider": {"@type": "Organization", "name": "Eurostar"},
            "departureDay": day.format("%Y-%m-%d").to_string(),
            "departureStation": station(&from),
            "arrivalStation": station(to.trim()),
        },
    }))
}

/// "Your train to … on 07/03/2030 is delayed (ref TESTZZ)", whose body says
/// "… your journey with us from A to B on 07/03/2030 (train number 9999)."
/// and "It will now leave A around 18:07 and arrive in B around 19:48." The
/// new times are the operator's word on this trip, read as a status; either
/// may be left out ("It will now arrive in B around 15:34"), not both.
pub fn read_delay(subject: &str, html: &str) -> Option<Value> {
    let (_, reference) = subject.trim().rsplit_once("(ref ")?;
    let reference = reference.strip_suffix(')')?.trim();
    if reference.len() < 5 || !reference.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let text = lines(html).join(" ");
    let (_, rest) = text.split_once("journey with us from ")?;
    let (from, rest) = rest.split_once(" to ")?;
    let (to, rest) = rest.split_once(" on ")?;
    let (date, rest) = rest.split_once(" (train number ")?;
    let (number, rest) = rest.split_once(')')?;
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let day = NaiveDate::parse_from_str(date.trim(), "%d/%m/%Y").ok()?;
    let clock = |after: &str| -> Option<NaiveTime> {
        let (_, t) = rest.split_once(after)?;
        NaiveTime::parse_from_str(t.get(..5)?, "%H:%M").ok()
    };
    // A delay that starts on the way gives only the new arrival.
    let leaves = clock(&format!("leave {from} around "));
    let arr = clock(&format!("arrive in {to} around "));
    if leaves.is_none() && arr.is_none() {
        return None;
    }
    let mut status = json!({"source": DELAY_SOURCE});
    if let Some(leaves) = leaves {
        status["departs"] = moment(day.and_time(leaves), from)?;
    }
    if let Some(arr) = arr {
        // An arrival before the departure is the next morning.
        let arrives = match leaves {
            Some(l) if arr < l => day.succ_opt()?.and_time(arr),
            _ => day.and_time(arr),
        };
        status["arrives"] = moment(arrives, to)?;
    }
    Some(json!({
        "@context": "http://schema.org",
        "@type": "TrainReservation",
        "reservationNumber": reference,
        ADVICE: true,
        STATUS: status,
        "reservationFor": {
            "@type": "TrainTrip",
            "provider": {"@type": "Organization", "name": "Eurostar"},
            "trainNumber": format!("Eurostar {number}"),
            "departureDay": day.format("%Y-%m-%d").to_string(),
            "departureStation": station(from),
            "arrivalStation": station(to),
        },
    }))
}

/// The email's HTML as one value per line: every tag a break, entities decoded.
fn lines(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut in_tag = false;
    let mut skip_depth: Option<String> = None;
    let mut tag = String::new();
    for ch in html.chars() {
        match (in_tag, ch) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
                if skip_depth.is_none() {
                    out.push(std::mem::take(&mut text));
                } else {
                    text.clear();
                }
            }
            (true, '>') => {
                in_tag = false;
                let name = tag
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                // Style and script hold no text worth reading.
                if (name == "style" || name == "script" || name == "head") && !tag.starts_with('/')
                {
                    skip_depth = Some(name);
                } else if tag.starts_with('/') && skip_depth.as_deref() == Some(name.as_str()) {
                    skip_depth = None;
                }
            }
            (true, c) => tag.push(c),
            (false, c) => text.push(c),
        }
    }
    out.push(text);
    out.into_iter()
        .map(|l| {
            html_escape::decode_html_entities(&l)
                .replace('\u{a0}', " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|l| !l.is_empty())
        .collect()
}

/// The stations Eurostar serves, by a word of the name its emails use: their
/// zone, and their Benerail code (as in `data/benerail.tsv`, which places them).
const STATIONS: [(&str, Tz, &str); 9] = [
    ("london", chrono_tz::Europe::London, "GBSPX"),
    ("ebbsfleet", chrono_tz::Europe::London, "GBEBF"),
    ("ashford", chrono_tz::Europe::London, "GBASI"),
    ("paris", chrono_tz::Europe::Paris, "FRPNO"),
    ("lille", chrono_tz::Europe::Paris, "FRLLE"),
    ("marne-la-vall", chrono_tz::Europe::Paris, "FRMLV"),
    ("brussels", chrono_tz::Europe::Brussels, "BEBMI"),
    ("amsterdam", chrono_tz::Europe::Amsterdam, "NLASC"),
    ("rotterdam", chrono_tz::Europe::Amsterdam, "NLRTC"),
];

fn known(station: &str) -> Option<&'static (&'static str, Tz, &'static str)> {
    let s = station.to_ascii_lowercase();
    STATIONS.iter().find(|(key, _, _)| s.contains(key))
}

/// The zone of a station Eurostar serves, by its name. A station not listed
/// gets none, and its times are shown as wall times without one.
fn zone(station: &str) -> Option<Tz> {
    known(station).map(|(_, tz, _)| *tz)
}

/// A station as kitinerary writes one, with its code when we know it.
fn station(name: &str) -> Value {
    match known(name) {
        Some((_, _, code)) => json!({
            "@type": "TrainStation",
            "name": name,
            "identifier": format!("benerail:{code}"),
        }),
        None => json!({"@type": "TrainStation", "name": name}),
    }
}

/// A wall time at a station as kitinerary writes one: with its offset and zone
/// when the station is known, the bare wall time otherwise.
fn moment(at: NaiveDateTime, station: &str) -> Option<Value> {
    match zone(station) {
        Some(tz) => {
            let dt = tz.from_local_datetime(&at).single()?;
            Some(json!({
                "@type": "QDateTime",
                "@value": dt.to_rfc3339(),
                "timezone": tz.name(),
            }))
        }
        None => Some(Value::String(at.format("%Y-%m-%dT%H:%M:%S").to_string())),
    }
}

/// "Coach 3 - Seat 41".
fn coach_and_seat(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("Coach ")?;
    let (coach, seat) = rest.split_once(" - Seat ")?;
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric());
    (ok(coach) && ok(seat)).then(|| (coach.to_string(), seat.to_string()))
}

/// One "Outbound"/"Return" block from its heading on: class, date, from, to,
/// departure and arrival, then the seat before the next block.
fn leg(block: &[String], reference: &str) -> Option<Value> {
    let [class, date, from, to, dep, arr, ..] = block else {
        return None;
    };
    let day = NaiveDate::parse_from_str(date, "%A, %e %B %Y").ok()?;
    let dep = NaiveTime::parse_from_str(dep, "%H:%M").ok()?;
    let arr = NaiveTime::parse_from_str(arr, "%H:%M").ok()?;
    let departs = day.and_time(dep);
    // An arrival before the departure is the next morning.
    let arrives = if arr < dep {
        day.succ_opt()?.and_time(arr)
    } else {
        day.and_time(arr)
    };
    let (coach, seat) = block.iter().find_map(|l| coach_and_seat(l))?;
    Some(json!({
        "@context": "http://schema.org",
        "@type": "TrainReservation",
        "reservationNumber": reference,
        "reservationStatus": "http://schema.org/ReservationConfirmed",
        STATEMENT: true,
        "reservationFor": {
            "@type": "TrainTrip",
            "provider": {"@type": "Organization", "name": "Eurostar"},
            "departureStation": station(from),
            "arrivalStation": station(to),
            "departureTime": moment(departs, from)?,
            "arrivalTime": moment(arrives, to)?,
        },
        "reservedTicket": {
            "@type": "Ticket",
            "name": class,
            "ticketedSeat": {"@type": "Seat", "seatSection": coach, "seatNumber": seat},
        },
    }))
}

/// The booking in a confirmation's HTML, as a JSON-LD array; `None` unless
/// every block reads.
pub fn read(html: &str) -> Option<Vec<Value>> {
    let lines = lines(html);
    let at = lines.iter().position(|l| l == "Booking reference:")?;
    let reference = lines.get(at + 1)?;
    if reference.len() < 5 || !reference.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .skip(at + 2)
        .filter(|(_, l)| matches!(l.as_str(), "Outbound" | "Return" | "Inbound"))
        .map(|(i, _)| i)
        .collect();
    if starts.is_empty() {
        return None;
    }
    let mut legs = Vec::new();
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(lines.len());
        legs.push(leg(&lines[start + 1..end], reference)?);
    }
    Some(legs)
}
