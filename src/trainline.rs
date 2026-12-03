//! Trainline's delay emails, read where kitinerary reads nothing.
//!
//! "Your train is delayed ⚠️", from `comms.trainline.com`. Its HTML (the
//! plain-text part is French and says less) gives the journey as booked and
//! as it now runs, with no booking reference and no train number:
//!
//! ```text
//! Your train to Testville Hbf will now depart at 16:15
//! Your journey on 07/03/2030 | Outward
//! 15:55 Paris Gare de l’Est | 16:15
//! 18:34 Testville Hbf | 19:09
//! ```
//!
//! Each line is a booked wall time and a station, then the new time when it
//! moved. The note carries the booked times as wall times; the itinerary
//! attaches it to the train booked then, there (`itinerary::merge`), and
//! places the new times in that train's zones.
//!
//! ⚠ **Only the shape measured is read.** Another gives nothing, and the
//! message stays under "Not understood", where it is seen.

use chrono::{NaiveDate, NaiveTime};
use serde_json::{Value, json};

use crate::eurostar::{ADVICE, STATUS};
use crate::html::lines;

/// Changes when what this reads changes, so stored messages are read again.
pub const VERSION: &str = "travel-trainline 2";

/// Shown as the source of a status read from one of these emails.
pub const SOURCE: &str = "Trainline email";

/// Whether this message is one this module reads.
pub fn applies(sender: &str, subject: &str) -> bool {
    sender.to_ascii_lowercase().contains("@comms.trainline.com")
        && subject.trim_start().starts_with("Your train is delayed")
}

/// "15:55 Paris Gare de l’Est": a time and a station.
fn stop(line: &str) -> Option<(NaiveTime, &str)> {
    let (t, name) = line.split_once(' ')?;
    let t = NaiveTime::parse_from_str(t, "%H:%M").ok()?;
    let name = name.trim();
    (!name.is_empty()).then_some((t, name))
}

/// A line that is a time alone: the new time of the stop above it.
fn moved(line: Option<&String>) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(line?, "%H:%M").ok()
}

/// The delay in an email's HTML, as an advice-only reservation carrying the
/// new times as wall times.
pub fn read_delay(html: &str) -> Option<Value> {
    let lines = lines(html);
    let at = lines
        .iter()
        .position(|l| l.starts_with("Your journey on "))?;
    let day = NaiveDate::parse_from_str(
        lines[at].strip_prefix("Your journey on ")?.trim(),
        "%d/%m/%Y",
    )
    .ok()?;
    let mut rest = lines[at + 1..]
        .iter()
        .skip_while(|l| !matches!(l.as_str(), "Outward" | "Return"));
    rest.next()?;
    let rest: Vec<&String> = rest.collect();
    let (dep, from) = stop(rest.first()?)?;
    let new_dep = moved(rest.get(1).copied());
    let after = if new_dep.is_some() { 2 } else { 1 };
    let (arr, to) = stop(rest.get(after)?)?;
    let new_arr = moved(rest.get(after + 1).copied());
    if new_dep.is_none() && new_arr.is_none() {
        return None;
    }
    let wall = |t: NaiveTime| day.and_time(t).format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut status = json!({"source": SOURCE});
    if let Some(t) = new_dep {
        status["departs_wall"] = json!(t.format("%H:%M").to_string());
    }
    if let Some(t) = new_arr {
        status["arrives_wall"] = json!(t.format("%H:%M").to_string());
    }
    Some(json!({
        "@context": "http://schema.org",
        "@type": "TrainReservation",
        ADVICE: true,
        STATUS: status,
        "reservationFor": {
            "@type": "TrainTrip",
            "departureStation": {"@type": "TrainStation", "name": from},
            "arrivalStation": {"@type": "TrainStation", "name": to},
            "departureTime": wall(dep),
            "arrivalTime": wall(arr),
        },
    }))
}
