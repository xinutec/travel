//! Booking.com's confirmation emails, read where kitinerary reads nothing.
//!
//! "Thanks! Your booking is confirmed at <hotel>" carries no markup, but a
//! fixed run of labelled values:
//!
//! ```text
//! Confirmation: | 1234567890 | … | Location | 1 Test Street, Testville, United States
//! Check-in | Saturday, 7 March 2030 | (15:00-00:00)
//! Check-out | Saturday, 14 March 2030 | (12:00)
//! ```
//!
//! A stay's times are windows, written several ways ("(from 15:00)",
//! "(until 11:00)", "(15:00 - 00:00)", "(3:00 PM-12:00 AM)"). Check-in is the
//! window's start, the earliest you may arrive; check-out its end, the latest
//! you must leave. Both are wall times: the email names no zone.
//!
//! ⚠ **Every field is checked, and one that does not read gives nothing.**

use chrono::{NaiveDate, NaiveTime};
use serde_json::{Value, json};

use crate::html::lines;

/// Changes when what this reads changes, so stored messages are read again.
pub const VERSION: &str = "travel-booking 1";

const CONFIRMED: &str = "Your booking is confirmed at ";

/// Whether this message is one this module reads.
pub fn applies(sender: &str, subject: &str) -> bool {
    sender.to_ascii_lowercase().contains("@booking.com") && subject.contains(CONFIRMED)
}

fn clock(t: &str) -> Option<NaiveTime> {
    let t = t.trim();
    NaiveTime::parse_from_str(t, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(t, "%I:%M %p"))
        .ok()
}

/// A window's start and end, either possibly open.
type Window = (Option<NaiveTime>, Option<NaiveTime>);

/// A window, "(from 15:00)", "(until 11:00)", "(15:00 - 00:00)".
fn window(line: &str) -> Option<Window> {
    let w = line.trim().strip_prefix('(')?.strip_suffix(')')?.trim();
    if let Some(t) = w.strip_prefix("from ") {
        return Some((Some(clock(t)?), None));
    }
    if let Some(t) = w.strip_prefix("until ") {
        return Some((None, Some(clock(t)?)));
    }
    match w.split_once('-') {
        Some((a, b)) => Some((Some(clock(a)?), Some(clock(b)?))),
        None => {
            let t = clock(w)?;
            Some((Some(t), Some(t)))
        }
    }
}

/// "Check-in | Saturday, 7 March 2030 | (15:00-00:00)": the day and its window.
fn day_and_window(lines: &[String], label: &str) -> Option<(NaiveDate, Window)> {
    let at = lines.iter().position(|l| l == label)?;
    let (_, date) = lines.get(at + 1)?.split_once(", ")?;
    let day = NaiveDate::parse_from_str(date.trim(), "%e %B %Y").ok()?;
    Some((day, window(lines.get(at + 2)?)?))
}

fn wall(day: NaiveDate, t: Option<NaiveTime>) -> String {
    match t {
        Some(t) => day.and_time(t).format("%Y-%m-%dT%H:%M:%S").to_string(),
        None => day.format("%Y-%m-%d").to_string(),
    }
}

/// The stay in a confirmation; `subject` names the hotel.
pub fn read(subject: &str, html: &str) -> Option<Value> {
    let (_, hotel) = subject.split_once(CONFIRMED)?;
    let hotel = hotel.trim();
    let lines = lines(html);
    let at = lines.iter().position(|l| l == "Confirmation:")?;
    let number = lines.get(at + 1)?;
    if number.len() < 6 || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // "Location", then the address; in the older layout, the hotel's name
    // then its address, the last such pair (the first is the greeting).
    let labelled = lines
        .iter()
        .position(|l| l == "Location")
        .and_then(|i| lines.get(i + 1))
        .filter(|a| a.contains(", "))
        .map(String::as_str);
    let address = labelled.or_else(|| {
        lines
            .windows(2)
            .rev()
            .find(|w| w[0] == hotel && w[1].contains(", "))
            .map(|w| w[1].as_str())
    });
    let (checkin, (from, _)) = day_and_window(&lines, "Check-in")?;
    let (checkout, (_, until)) = day_and_window(&lines, "Check-out")?;
    if checkout < checkin {
        return None;
    }
    let mut place = json!({"@type": "LodgingBusiness", "name": hotel});
    if let Some(a) = address {
        let country = a.rsplit_once(", ").map(|(_, c)| c.trim());
        place["address"] = json!({
            "@type": "PostalAddress",
            "streetAddress": a,
            "addressCountry": country,
        });
    }
    Some(json!({
        "@context": "http://schema.org",
        "@type": "LodgingReservation",
        "reservationNumber": number,
        "reservationFor": place,
        "checkinTime": wall(checkin, from),
        "checkoutTime": wall(checkout, until),
    }))
}
