//! Following the owner along the commute: from their last fixes and what
//! health sees them doing, how far along they are, and when they can be on
//! the platform.
//!
//! The distances and speeds here were measured against the owner's own
//! commutes, replayed minute by minute as the server knew them. Replay again
//! before changing one: a rule that reads well can still never fire in a loop
//! that plans anew each minute.

use chrono::{DateTime, Duration, Utc};
use health_api::v1::Doing;
use serde::Serialize;

use super::{Catch, Phase, StationWalk};
use crate::itinerary::Geo;
use crate::position::Track;
use crate::status::transitous::metres;

/// At home or at work is a fresh position within this of the place. All but
/// four of the 116 510 good fixes taken while staying at either were (ten
/// weeks of 2026).
const AT_PLACE_M: f64 = 100.0;

/// Time to get out of the door before the walk: the lift, a coat. Health's
/// walk starts when the owner leaves the building, so this is not in it, and
/// a leave-by a minute away is no use.
const READY: Duration = Duration::minutes(5);

/// At the station: a fresh position within this of it. A big interchange
/// (King's Cross) has platforms that far from its point on the map.
const AT_STATION_M: f64 = 300.0;

/// From reaching the station to standing on the platform.
const TO_PLATFORM: Duration = Duration::minutes(2);

/// How fast a train gets away from the station over its first minutes, stops
/// and all, in metres a second.
const TRAIN: f64 = 15.0;

/// A commute under way goes on only while the loop kept planning it: a gap
/// longer than this (the server down, the phone silent above ground) ends it.
const GOES_ON: Duration = Duration::minutes(15);

/// No commute takes longer than this from leaving.
const LONGEST: Duration = Duration::hours(2);

/// Aboard, the screen stays until this after the train's arrival, unless the
/// owner is seen at the other end first.
const AFTER_ARRIVAL: Duration = Duration::minutes(15);

/// Health's account of now counts while it is no further behind than this.
const HEALTH_FRESH: Duration = Duration::minutes(5);

/// Where the owner is, as the last fresh position says.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Here {
    /// A good fix within the last half hour.
    pub fresh: bool,
    pub at_start: bool,
    pub at_end: bool,
    /// Metres to the day's station, when both are known and the position is
    /// fresh.
    pub to_station_m: Option<f64>,
    /// When the position was taken.
    pub seen_at: Option<DateTime<Utc>>,
    /// At the station, and since when.
    pub at_station: Option<DateTime<Utc>>,
    /// Riding, by the fixes alone ([`Track::riding`]), and since when: after
    /// the last fix on foot, and no sooner than a train had to leave the
    /// station to be where they are (a silent phone may have been home last).
    pub riding: Option<DateTime<Utc>>,
    /// What health's decoded day says the owner is doing.
    pub health: Option<HealthNow>,
}

impl Here {
    /// Where a `track` with a fresh sure fix puts the owner between `from` and `to`, by way
    /// of the day's `station`, when that is known. `there_since` is when they
    /// reached it, if they were there a minute ago.
    pub fn seen(
        from: Geo,
        to: Geo,
        station: Option<Geo>,
        there_since: Option<DateTime<Utc>>,
        track: Option<Track>,
        health: Option<HealthNow>,
    ) -> Here {
        let last = track.and_then(|t| t.sure());
        let near = |place: Geo| last.is_some_and(|p| metres(p.at, place) <= AT_PLACE_M);
        let to_station_m = last.zip(station).map(|(p, s)| metres(p.at, s));
        let seen_at = last.map(|p| p.taken);
        let left = seen_at
            .zip(to_station_m)
            .map(|(t, m)| t - Duration::seconds((m / TRAIN).round() as i64));
        let on_foot = track.and_then(|t| t.riding());
        Here {
            fresh: last.is_some(),
            at_start: near(from),
            at_end: near(to),
            to_station_m,
            seen_at,
            at_station: to_station_m
                .filter(|m| *m <= AT_STATION_M)
                .and(there_since.or(seen_at)),
            riding: on_foot.map(|t| left.map_or(t, |l| t.max(l))),
            health,
        }
    }

    /// Health's account, when it is recent.
    fn told(&self, now: DateTime<Utc>) -> Option<HealthNow> {
        self.health.filter(|h| now - h.until <= HEALTH_FRESH)
    }

    /// When the ride the owner is on began: as health saw it, else by the
    /// fixes. `None` when they are not riding.
    pub fn boarded_at(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.told(now)
            .filter(|h| h.doing == Doing::Train)
            .map(|h| h.since)
            .or(self.riding)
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
    // Health sees leaving from the shape of the fixes, before a radius does.
    let moving = here
        .told(now)
        .is_some_and(|h| matches!(h.doing, Doing::Walking | Doing::Train | Doing::Driving));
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
    match b.phase {
        Phase::Aboard => {
            let landed = b
                .first
                .as_ref()
                .is_none_or(|c| now > c.arrives + AFTER_ARRIVAL);
            (!landed).then_some(Phase::Aboard)
        }
        // Whichever train it is, and though no fix put the owner at the
        // station first (a silent phone sends the whole walk at once).
        _ if here.boarded_at(now).is_some() => Some(Phase::Aboard),
        _ if here.at_station.is_some() => Some(Phase::Station),
        Phase::Station if !here.fresh => Some(Phase::Station),
        // Leaving is seen, by a fix or by health, and never taken from
        // silence: at night the phone reports once an hour.
        Phase::Start if !here.fresh && !moving => due.then_some(Phase::Start),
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
/// rest of it, of `whole_m` from the start to the station; at the station,
/// [`TO_PLATFORM`] after reaching it, and from then on at once.
pub fn on_platform(
    phase: Phase,
    here: &Here,
    walk: &StationWalk,
    whole_m: Option<f64>,
    now: DateTime<Utc>,
) -> DateTime<Utc> {
    match phase {
        Phase::Start => now + READY + walk.leaving(),
        Phase::Way => {
            let left = here.to_station_m.zip(whole_m);
            now + left.map_or(TO_PLATFORM, |(left, whole)| walk_left(walk, left, whole))
        }
        Phase::Station | Phase::Aboard => now.max(here.at_station.unwrap_or(now) + TO_PLATFORM),
    }
}
