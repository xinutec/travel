//! The commute, both ways, by what London runs now: to work on a weekday
//! morning while the owner is at home, and home on a weekday afternoon and
//! evening while they are at work. The minute loop plans it ([`plan`]): how
//! far along the owner is ([`following`]), their own walk to the station
//! (health's journeys for that way, else the planner's), TfL's fastest routes
//! from the platform, and the live train each would catch ([`trains`]). The
//! card shows what the loop last kept ([`kept`]); the server decides, as for
//! leave times.

mod following;
mod kept;
mod plan;
mod trains;

use chrono::{DateTime, Datelike, Duration, Timelike, Utc, Weekday};
use chrono_tz::Europe::London;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::saved::Role;
use crate::tfl::LineStatus;

pub use following::{Before, HealthNow, Here, on_platform, phase, walk_left};
pub use kept::{SHOWN_FOR, shown};
pub use plan::plan_due;
pub use trains::{StopOrders, boarded, catches};

/// Where the commute is bound, and so where it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Bound {
    /// From home, in the morning.
    Work,
    /// From work, in the afternoon and evening.
    Home,
}

impl Bound {
    pub const BOTH: [Bound; 2] = [Bound::Work, Bound::Home];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Bound::Work => "work",
            Bound::Home => "home",
        }
    }

    fn from(self) -> Role {
        match self {
            Bound::Work => Role::Home,
            Bound::Home => Role::Work,
        }
    }

    fn to(self) -> Role {
        match self {
            Bound::Work => Role::Work,
            Bound::Home => Role::Home,
        }
    }

    /// London hours, from and until. To work: from the first trains until
    /// the owner's latest measured leaving (14:24), with a margin. Home: from
    /// the afternoon until midnight (their latest measured, 22:00). The two may
    /// overlap, as each begins at its own end.
    fn hours(self) -> (u32, u32) {
        match self {
            Bound::Work => (5, 15),
            Bound::Home => (14, 24),
        }
    }
}

/// Whether `now` is in `bound`'s hours: Monday to Friday, London time.
pub fn due(bound: Bound, now: DateTime<Utc>) -> bool {
    let local = now.with_timezone(&London);
    let (from, until) = bound.hours();
    !matches!(local.weekday(), Weekday::Sat | Weekday::Sun) && (from..until).contains(&local.hour())
}

/// Where the walk's minutes come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum WalkSource {
    /// The owner's own walks, as health measured them.
    Health,
    /// TfL's planner, until health knows.
    Planner,
}

/// The walk from where the owner is to the platform, in minutes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StationWalk {
    /// Most days.
    pub median_min: f64,
    /// Four days in five: what leaving is timed by.
    pub p80_min: f64,
    /// Walks measured; 0 from the planner.
    pub n: u32,
    pub source: WalkSource,
}

impl StationWalk {
    /// From health's journeys, when health has measured the walk.
    fn by_health(j: &health_api::v1::Journeys) -> Option<StationWalk> {
        let w = j.walking.as_ref()?;
        Some(StationWalk {
            median_min: w.median_min,
            p80_min: w.p80_min,
            n: w.n,
            source: WalkSource::Health,
        })
    }

    fn by_planner(minutes: i64) -> StationWalk {
        StationWalk {
            median_min: minutes as f64,
            p80_min: minutes as f64,
            n: 0,
            source: WalkSource::Planner,
        }
    }

    /// What leaving is timed by.
    fn leaving(&self) -> Duration {
        Duration::seconds((self.p80_min * 60.0).round() as i64)
    }
}

/// One train to catch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Catch {
    /// "Metropolitan".
    pub line: String,
    /// Where the train is going, when the live board says.
    pub towards: Option<String>,
    /// Leave by: the departure less the walk most days take at most.
    #[ts(type = "string")]
    pub leave_by: DateTime<Utc>,
    #[ts(type = "string")]
    pub departs: DateTime<Utc>,
    /// At the other end: the planner's ride, moved by how the live train
    /// differs.
    #[ts(type = "string")]
    pub arrives: DateTime<Utc>,
    pub changes: u32,
    /// Whether `departs` is a live prediction, not the timetable.
    pub live: bool,
}

/// How far along the commute the owner is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Phase {
    /// Still where it starts: when to leave.
    Start,
    /// Left, walking to the station: which train they will be in time for.
    Way,
    /// At the station: the next trains, live when the board reaches them.
    Station,
    /// On a train: when it gets there.
    Aboard,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Phase::Start => "start",
            Phase::Way => "way",
            Phase::Station => "station",
            Phase::Aboard => "aboard",
        }
    }
}

/// The commute as the card shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Commute {
    pub bound: Bound,
    pub phase: Phase,
    pub station: String,
    pub walk: StationWalk,
    /// Soonest there first.
    pub catches: Vec<Catch>,
    /// Lines on these routes not on Good Service; `None` when TfL did not say.
    pub troubles: Option<Vec<LineStatus>>,
    #[ts(type = "string")]
    pub planned_at: DateTime<Utc>,
}
