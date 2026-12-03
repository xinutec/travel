//! Trainline's delay emails, read where kitinerary reads nothing.
//!
//! "Your train is delayed ⚠️", from `comms.trainline.com`, says only where the
//! train goes and when it now leaves, as a wall time:
//!
//! ```text
//! Votre train pour Testville Hbf partira finalement à 16:40
//! ```
//!
//! No booking reference, no train number, no date. So the status it gives
//! names the destination, the day the email came, and the new time; the
//! itinerary attaches it to the one train that fits (`itinerary::merge`), or
//! to none.
//!
//! ⚠ **Only the shape measured is read.** Another wording gives nothing, and
//! the message stays under "Not understood", where it is seen.

use chrono::{DateTime, NaiveTime, Utc};
use serde_json::{Value, json};

use crate::eurostar::{ADVICE, STATUS};
use crate::html::lines;

/// Changes when what this reads changes, so stored messages are read again.
pub const VERSION: &str = "travel-trainline 1";

/// Shown as the source of a status read from one of these emails.
pub const SOURCE: &str = "Trainline email";

/// Whether this message is one this module reads.
pub fn applies(sender: &str, subject: &str) -> bool {
    sender.to_ascii_lowercase().contains("@comms.trainline.com")
        && subject.trim_start().starts_with("Your train is delayed")
}

/// The delay in an email's HTML, as an advice-only reservation carrying a
/// status; `received` dates it.
pub fn read_delay(html: &str, received: DateTime<Utc>) -> Option<Value> {
    let text = lines(html).join(" ");
    let (_, rest) = text.split_once("Votre train pour ")?;
    let (to, rest) = rest.split_once(" partira finalement à ")?;
    let at = NaiveTime::parse_from_str(rest.get(..5)?, "%H:%M").ok()?;
    let to = to.trim();
    if to.is_empty() {
        return None;
    }
    Some(json!({
        "@context": "http://schema.org",
        "@type": "TrainReservation",
        ADVICE: true,
        STATUS: {
            "source": SOURCE,
            "departs_wall": at.format("%H:%M").to_string(),
        },
        "reservationFor": {
            "@type": "TrainTrip",
            "departureDay": received.format("%Y-%m-%d").to_string(),
            "arrivalStation": {"@type": "TrainStation", "name": to},
        },
    }))
}
