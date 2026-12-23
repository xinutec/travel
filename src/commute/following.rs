//! Following the owner along the commute: from their last position and what
//! health sees them doing, how far along they are, and when they can be on
//! the platform.

use chrono::{DateTime, Duration, Utc};
use health_api::v1::Doing;
use serde::Serialize;

use super::{Catch, Phase, StationWalk};
use crate::itinerary::Geo;
use crate::leave::Position;
use crate::status::transitous::metres;

/// At home or at work is a fresh position within this of the place.
const AT_PLACE_M: f64 = 150.0;

/// Time to get out of the door before the walk: the lift, a coat. Health's
/// walk starts when the owner leaves the building, so this is not in it, and
/// a leave-by a minute away is no use.
const READY: Duration = Duration::minutes(5);

/// At the station: a fresh position within this of it. A big interchange
/// (King's Cross) spreads its entrances that far.
const AT_STATION_M: f64 = 250.0;

/// From the station's door to the platform.
const TO_PLATFORM: Duration = Duration::minutes(2);

/// A commute under way goes on only while the loop kept planning it: a gap
/// longer than this (the server down, the phone silent above ground) ends it.
const GOES_ON: Duration = Duration::minutes(15);

/// No commute takes longer than this from leaving.
const LONGEST: Duration = Duration::hours(2);

/// Aboard, the card stays until this after the train's arrival, unless the
/// owner is seen at the other end first.
const AFTER_ARRIVAL: Duration = Duration::minutes(15);

/// Health's account of now counts while it is no further behind than this.
const HEALTH_FRESH: Duration = Duration::minutes(5);

/// Past the station: a fix this much farther from the start than the
/// station is, after a train has left, is on it (no walk goes that way
/// first).
const BEYOND_M: f64 = 500.0;

/// Where the owner is, as the last fresh position says.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Here {
    /// A position within the last half hour.
    pub fresh: bool,
    pub at_start: bool,
    pub at_end: bool,
    /// Metres to the day's station, when both are known and the position is
    /// fresh.
    pub to_station_m: Option<f64>,
    /// When the position was taken.
    pub seen_at: Option<DateTime<Utc>>,
    /// A fresh fix well past the station, seen from the start.
    pub beyond_station: bool,
    /// What health's decoded day says the owner is doing.
    pub health: Option<HealthNow>,
}

impl Here {
    /// Where `pos` puts the owner between `from` and `to`, by way of the
    /// day's `station`, when that is known.
    pub fn seen(
        from: Geo,
        to: Geo,
        station: Option<Geo>,
        pos: Option<Position>,
        health: Option<HealthNow>,
    ) -> Here {
        let near = |place: Geo| pos.is_some_and(|p| metres(p.at, place) <= AT_PLACE_M);
        let and_station = pos.zip(station);
        Here {
            fresh: pos.is_some(),
            at_start: near(from),
            at_end: near(to),
            to_station_m: and_station.map(|(p, s)| metres(p.at, s)),
            seen_at: pos.map(|p| p.taken),
            beyond_station: and_station
                .is_some_and(|(p, s)| metres(p.at, from) > metres(s, from) + BEYOND_M),
            health,
        }
    }
}

/// Health's account of now (`/internal/v1/now`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct HealthNow {
    pub doing: health_api::v1::Doing,
    pub since: DateTime<Utc>,
    /// Observed up to.
    pub until: DateTime<Utc>,
}

impl HealthNow {
    /// `None` when its times are no times.
    pub(super) fn read(n: &health_api::v1::Now) -> Option<HealthNow> {
        Some(HealthNow {
            doing: n.doing,
            since: DateTime::from_timestamp(n.since, 0)?,
            until: DateTime::from_timestamp(n.until, 0)?,
        })
    }
}

/// The last plan, as the loop kept it.
#[derive(Debug, Clone, PartialEq)]
pub struct Before {
    pub phase: Phase,
    pub planned_at: DateTime<Utc>,
    pub left_at: Option<DateTime<Utc>>,
    /// The train the plan put first.
    pub first: Option<Catch>,
}

/// How far along the commute the owner is now, or `None` when there is no
/// commute to show: not its hours at the start, arrived, or not under way.
/// Leaving the start begins it; it goes on while the loop keeps planning it.
pub fn phase(before: Option<&Before>, here: Here, due: bool, now: DateTime<Utc>) -> Option<Phase> {
    if here.at_end {
        return None;
    }
    // Health's account, when it is recent: it sees leaving and boarding from
    // the shape of the fixes, before a radius does and underground.
    let told = here.health.filter(|h| now - h.until <= HEALTH_FRESH);
    let on_train = told.is_some_and(|h| h.doing == Doing::Train);
    let moving =
        told.is_some_and(|h| matches!(h.doing, Doing::Walking | Doing::Train | Doing::Driving));
    if here.at_start && !moving {
        return due.then_some(Phase::Start);
    }
    // Moving within the start's radius begins the commute only from a plan
    // there: health may call any walk a walk.
    if here.at_start && before.is_none() {
        return None;
    }
    // Under way only after a plan, recently, and not for ever.
    let b = before.filter(|b| now - b.planned_at <= GOES_ON)?;
    if b.left_at.is_some_and(|left| now - left > LONGEST) {
        return None;
    }
    let near = here.to_station_m.is_some_and(|m| m <= AT_STATION_M);
    let gone = b.first.as_ref().is_some_and(|c| now >= c.departs);
    // Seen at the station after the train left. Underground the phone has no
    // fix, so the last one, at the entrance, stays fresh for a while: it says
    // nothing about after the departure.
    let still_there = near
        && b.first
            .as_ref()
            .is_some_and(|c| here.seen_at.is_some_and(|t| t >= c.departs));
    match b.phase {
        Phase::Aboard => {
            let landed = b
                .first
                .as_ref()
                .is_none_or(|c| now > c.arrives + AFTER_ARRIVAL);
            (!landed).then_some(Phase::Aboard)
        }
        // Health says a train: on it.
        _ if on_train => Some(Phase::Aboard),
        // The train has gone and the owner was not seen at the station since:
        // on it.
        Phase::Station if gone && !still_there => Some(Phase::Aboard),
        // Seen well past the station after a train left: on it, though no
        // fix ever put the owner at the station (underground to the platform).
        Phase::Way if gone && here.beyond_station => Some(Phase::Aboard),
        // At the station, then well past it: on a train, whichever it was
        // (one sooner than planned, caught at a run).
        Phase::Station if here.beyond_station => Some(Phase::Aboard),
        _ if near => Some(Phase::Station),
        Phase::Station if !here.fresh => Some(Phase::Station),
        _ => Some(Phase::Way),
    }
}

/// How long the rest of the walk takes, from `to_station_m` of a walk whose
/// whole is `whole_m` and `walk` minutes: the same pace, never less than a
/// fifth or more than a fifth over.
pub fn walk_left(walk: &StationWalk, to_station_m: f64, whole_m: f64) -> Duration {
    let share = if whole_m > 0.0 {
        (to_station_m / whole_m).clamp(0.2, 1.2)
    } else {
        1.0
    };
    Duration::seconds((walk.p80_min * 60.0 * share).round() as i64)
}

/// When the owner can be on the platform: from the start, ready first (no
/// leave-by sooner than [`READY`] from now) and the whole walk; on the way, the
/// rest of it, of `whole_m` from the start to the station; at the station, its
/// door to the platform.
pub(super) fn on_platform(
    phase: Phase,
    here: &Here,
    walk: &StationWalk,
    whole_m: Option<f64>,
    now: DateTime<Utc>,
) -> DateTime<Utc> {
    now + match phase {
        Phase::Start => READY + walk.leaving(),
        Phase::Way => here
            .to_station_m
            .zip(whole_m)
            .map_or(TO_PLATFORM, |(left, whole)| walk_left(walk, left, whole)),
        Phase::Station | Phase::Aboard => TO_PLATFORM,
    }
}
