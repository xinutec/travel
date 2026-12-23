//! Telling the owner when a train they are taking changes: later, back on
//! time, a new platform, cancelled. Posted to ntfy, which their phone and
//! browser show at once.
//!
//! ⚠ **Each look-up is compared with what the owner was last TOLD**, not with
//! the previous look-up: a delay creeping 5, 6, 7 minutes says nothing until it
//! has moved [`STEP`] minutes from the last message. What was told is kept per
//! leg (`leg_status.notified`).
//!
//! Before the train leaves, its departure is watched; once it has left, its
//! arrival, starting from what is already known, so leaving 20 minutes late is
//! not told twice as arriving 20 minutes late.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::itinerary::Leg;
use crate::status::{Call, Status};

/// How far a delay must move from the last message to be worth another.
pub const STEP: i64 = 5;

/// Which call of the train is being watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Watch {
    #[default]
    Departure,
    Arrival,
}

/// What the owner was last told about a leg.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Told {
    pub watch: Watch,
    /// Minutes late, as last told (0 until a delay was).
    pub late: i64,
    /// The platform last told, or the timetabled one.
    pub track: Option<String>,
    pub cancelled: bool,
}

/// One message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alert {
    pub title: String,
    pub body: String,
    /// ntfy's 1–5; a cancellation is 5.
    pub priority: u8,
}

fn late(c: &Call) -> Option<i64> {
    c.expected.map(|e| (e - c.scheduled).num_minutes())
}

/// The clock time of an instant in a zone, or in UTC (said) without one.
fn clock(at: DateTime<Utc>, zone: Option<&str>) -> String {
    match zone.and_then(|z| z.parse::<chrono_tz::Tz>().ok()) {
        Some(tz) => at.with_timezone(&tz).format("%H:%M").to_string(),
        None => format!("{} UTC", at.format("%H:%M")),
    }
}

/// What to tell about `leg` now that its status is `now_status`, given what
/// was told before; and what will then have been told.
pub fn changes(
    leg: &Leg,
    status: &Status,
    before: &Told,
    now: DateTime<Utc>,
) -> (Vec<Alert>, Told) {
    let name = leg
        .name
        .as_deref()
        .or(leg.provider.as_deref())
        .unwrap_or("Your train");
    let mut told = before.clone();
    let mut out = Vec::new();

    if status.cancelled {
        if !before.cancelled {
            out.push(Alert {
                title: format!("{name} is cancelled"),
                body: format!(
                    "{} → {}, as the operator now says.",
                    leg.from.as_ref().map_or("?", |p| p.name.as_str()),
                    leg.to.as_ref().map_or("?", |p| p.name.as_str())
                ),
                priority: 5,
            });
            told.cancelled = true;
        }
        return (out, told);
    }
    told.cancelled = false;

    // Once it has left, its arrival is what matters; the switch is silent.
    let departed = status
        .departure
        .as_ref()
        .is_some_and(|d| d.expected.unwrap_or(d.scheduled) <= now);
    let (call, place, zone, verb, watch) = match (departed, &status.arrival) {
        (true, Some(a)) => (
            Some(a),
            leg.to.as_ref(),
            leg.ends.zone.as_deref(),
            "Arrives at",
            Watch::Arrival,
        ),
        _ => (
            status.departure.as_ref(),
            leg.from.as_ref(),
            leg.starts.zone.as_deref(),
            "Leaves",
            Watch::Departure,
        ),
    };
    let Some(call) = call else { return (out, told) };
    if watch != before.watch {
        told = Told {
            watch,
            late: late(call).unwrap_or(0),
            track: call.track.clone().or_else(|| call.scheduled_track.clone()),
            cancelled: false,
        };
        return (out, told);
    }

    let station = place.map_or(String::new(), |p| format!(" {}", p.name));
    if let Some(minutes) = late(call)
        && (minutes - before.late).abs() >= STEP
    {
        let expected = call.expected.unwrap_or(call.scheduled);
        let (title, body) = if minutes < STEP {
            (
                format!("{name} is on time again"),
                format!("{verb}{station} at {}.", clock(expected, zone)),
            )
        } else {
            (
                format!("{name} is {minutes} min late"),
                format!(
                    "{verb}{station} at {} instead of {}.",
                    clock(expected, zone),
                    clock(call.scheduled, zone)
                ),
            )
        };
        out.push(Alert {
            title,
            body,
            priority: 4,
        });
        told.late = minutes;
    }

    let known = before
        .track
        .clone()
        .or_else(|| call.scheduled_track.clone());
    if let Some(track) = &call.track
        && known.as_ref().is_some_and(|k| k != track)
    {
        out.push(Alert {
            title: format!("{name}: platform {track}"),
            body: format!(
                "{verb}{station} from platform {track}, not {}.",
                known.as_deref().unwrap_or("?")
            ),
            priority: 4,
        });
    }
    if call.track.is_some() {
        told.track.clone_from(&call.track);
    }
    (out, told)
}

/// How long before the planned leave time the owner is told to go.
pub const LEAVE_EARLY: chrono::Duration = chrono::Duration::minutes(2);

/// What to tell about leaving for `leg` now, and what will then have been
/// told (`told_for`: the leave time told, `None` for nothing standing).
///
/// "Time to leave" from [`LEAVE_EARLY`] before the planned time until being at
/// the station is due; again when a later plan says to go [`STEP`] or more
/// minutes earlier. When a later plan says the owner may go [`STEP`] or more
/// minutes LATER than told, and that time is still ahead, a correction: the
/// earlier message no longer stands, and "time to leave" comes again then.
pub fn leave_now(
    leg: &Leg,
    plan: &crate::leave::Leave,
    by: &crate::be_there::BeThere,
    told_for: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<(Alert, Option<DateTime<Utc>>)> {
    let target = crate::leave::target(by) + crate::leave::delay_moves(leg);
    if now >= target {
        return None;
    }
    let step = chrono::Duration::minutes(STEP);
    let name = leg
        .name
        .as_deref()
        .or(leg.provider.as_deref())
        .unwrap_or("your train");
    let zone = leg.starts.zone.as_deref();
    let station = leg.from.as_ref().map_or("the station", |p| p.name.as_str());
    let way = match &plan.ride {
        Some(r) => format!("{} at {} from {}", r.line, clock(r.at, zone), r.from),
        None => "On foot".to_string(),
    };
    let by_when = format!("to be at {station} by {}", clock(target, zone));
    match told_for {
        Some(t) if plan.at >= t + step && now < plan.at - LEAVE_EARLY => Some((
            Alert {
                title: format!("No rush: leave for {name} at {}", clock(plan.at, zone)),
                body: format!("{way}, {by_when}."),
                priority: 3,
            },
            None,
        )),
        Some(t) if plan.at > t - step => None,
        _ if now < plan.at - LEAVE_EARLY => None,
        _ => Some((
            Alert {
                title: format!("Time to leave for {name}"),
                body: format!("{way}, {by_when}."),
                priority: 4,
            },
            Some(plan.at),
        )),
    }
}

/// Where alerts go: an ntfy server and the topic's publishing token.
pub struct Ntfy<'a> {
    pub http: &'a reqwest::Client,
    /// `http://ntfy.ntfy.svc.cluster.local`, or a stand-in in tests.
    pub base: &'a str,
    pub token: &'a str,
}

/// The topic travel posts to.
pub const TOPIC: &str = "travel";

impl Ntfy<'_> {
    /// Posts as JSON, which carries any text; headers would take ASCII only,
    /// and station names are not.
    pub async fn send(&self, alert: &Alert) -> Result<()> {
        self.http
            .post(self.base.trim_end_matches('/'))
            .bearer_auth(self.token)
            .json(&serde_json::json!({
                "topic": TOPIC,
                "title": alert.title,
                "message": alert.body,
                "priority": alert.priority,
                "tags": ["train"],
                "click": "https://travel.xinutec.org/",
            }))
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .context("posting to ntfy")?
            .error_for_status()
            .context("posting to ntfy")?;
        Ok(())
    }
}
