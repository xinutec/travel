//! How a train is running: expected times, platforms, cancellation, from
//! Transitous (docs/design/status.md). A status is a layer over the booked
//! leg, never written into it, and it is looked up only when the open data's
//! own timetable agrees with the booking.

pub mod poll;
pub mod transitous;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One stop of the train: when it was timetabled, when it is expected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Call {
    #[ts(type = "string")]
    pub scheduled: DateTime<Utc>,
    /// The prediction; only when the source has real-time data.
    #[ts(type = "string | null")]
    pub expected: Option<DateTime<Utc>>,
    /// The platform as it stands now.
    pub track: Option<String>,
    /// The timetabled platform, when the source gives one apart.
    pub scheduled_track: Option<String>,
    pub cancelled: bool,
}

/// What is known about a leg's run, and where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Status {
    /// Who said so: "Transitous".
    pub source: String,
    #[ts(type = "string")]
    pub checked_at: DateTime<Utc>,
    /// The boarding stop.
    pub departure: Option<Call>,
    /// The stop you leave the train at.
    pub arrival: Option<Call>,
    /// The whole train is cancelled.
    pub cancelled: bool,
    /// The source had real-time data for this train; without it the times
    /// are the timetable, not a confirmation.
    pub real_time: bool,
}

/// One status from two for one leg (an operator's email, a Transitous
/// look-up): the newer word on how it runs, which a timetable is not. The
/// other adds what that leaves unsaid, as an email does the platforms.
pub fn newer(a: Option<Status>, b: Option<Status>) -> Option<Status> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let word = |s: &Status| (s.real_time, s.checked_at);
            let (lead, other) = if word(&b) > word(&a) { (b, a) } else { (a, b) };
            Some(Status {
                departure: both(lead.departure, other.departure),
                arrival: both(lead.arrival, other.arrival),
                cancelled: lead.cancelled || other.cancelled,
                ..lead
            })
        }
        (a, b) => a.or(b),
    }
}

/// One end of a leg from two: the first's, with a platform only the other has.
fn both(lead: Option<Call>, other: Option<Call>) -> Option<Call> {
    match (lead, other) {
        (Some(lead), Some(other)) if lead.track.is_none() => Some(Call {
            track: other.track,
            scheduled_track: other.scheduled_track,
            ..lead
        }),
        (lead, other) => lead.or(other),
    }
}
