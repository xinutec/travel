//! A change of trains: the ride a ride leads to on the same journey, and
//! whether it is made. The screens say it ([`Leg::change`]), and a delay that
//! breaks it is told (`alerts.rs`).

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use ts_rs::TS;

use crate::be_there::Source;
use crate::itinerary::{Kind, Leg, Place};
use crate::leave::{JOURNEY_GAP, OFF_THE_TRAIN, THERE_M, arrives, delay_moves, target};
use crate::status::transitous::metres;

/// How the change to a ride from the one before it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Change {
    /// The minutes left over before being due at its station; below zero, the
    /// change is too short.
    #[ts(type = "number")]
    pub spare: i64,
    /// Too short even for its last moment: its gates close, or it leaves,
    /// before the owner is there.
    pub missed: bool,
}

/// The owner on their way from one ride to the next, as things stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meeting {
    /// When they are at the next one's station.
    pub there: DateTime<Utc>,
    /// The minutes left over before they are due there.
    pub spare: i64,
    /// Its last moment: when its gates close, or it leaves.
    pub closes: DateTime<Utc>,
}

impl Meeting {
    pub fn missed(&self) -> bool {
        self.there > self.closes
    }
}

/// When a leg leaves: as expected, else as booked.
pub fn leaves(leg: &Leg) -> Option<DateTime<Utc>> {
    leg.status
        .as_ref()
        .and_then(|s| s.departure.as_ref())
        .map(|c| c.expected.unwrap_or(c.scheduled))
        .or_else(|| leg.starts.instant())
}

/// When a leg is in, to change from it. `None` when it leaves late and nobody
/// says how late it will be in: that it makes up the time is not to be counted
/// on.
fn comes_in(leg: &Leg) -> Option<DateTime<Utc>> {
    let status = leg.status.as_ref();
    let late = status
        .and_then(|s| s.departure.as_ref())
        .is_some_and(|d| d.expected.is_some_and(|e| e - d.scheduled >= LATE));
    let foretold = status
        .and_then(|s| s.arrival.as_ref())
        .is_some_and(|a| a.expected.is_some());
    (foretold || !late).then_some(())?;
    arrives(leg)
}

/// Off the timetable by less than this is on time.
const LATE: Duration = Duration::minutes(3);

/// The changes in `legs`, by index: a ride, and the one it leads to. That is
/// the next one booked to leave once it is in, if on the same journey: within
/// [`JOURNEY_GAP`] as things stand. One missed by a delay is still the one.
pub fn pairs(legs: &[Leg]) -> Vec<(usize, usize)> {
    let rides = || {
        legs.iter()
            .enumerate()
            .filter(|(_, l)| l.is_ride() && !l.is_cancelled())
    };
    rides()
        .filter_map(|(i, a)| {
            let arrives = arrives(a)?;
            let booked_in = a.ends.instant().unwrap_or(arrives);
            let (j, b, booked) = rides()
                .filter_map(|(j, b)| Some((j, b, b.starts.instant()?)))
                .filter(|(_, _, booked)| *booked >= booked_in)
                .min_by_key(|(_, _, booked)| *booked)?;
            (leaves(b)?.max(booked) - arrives < JOURNEY_GAP).then_some((i, j))
        })
        .collect()
}

/// Whether two names are one station: the same, or as good as in one spot.
fn one_station(a: &Place, b: &Place) -> bool {
    a.name.eq_ignore_ascii_case(&b.name)
        || matches!((a.geo, b.geo), (Some(a), Some(b)) if metres(a, b) <= THERE_M)
}

/// The change from `a` to `b`: off `a` as expected, or `later`, and by the way
/// across town where `b` leaves from another station. `None` where the way
/// across is not known, or when `a` is in.
pub fn meeting(a: &Leg, b: &Leg, later: Duration) -> Option<Meeting> {
    let arrives = comes_in(a)? + later;
    let by = b.be_there.as_ref()?;
    // Due as advised for it, or else when it leaves as things stand.
    let planned = by.utc + delay_moves(b);
    let closes = match by.gates {
        Some(gates) => gates + delay_moves(b),
        None => leaves(b)?,
    };
    let due = match by.source {
        Source::Departure => leaves(b)?,
        // Hours at an airport are for getting in from the town.
        _ if b.kind == Kind::Flight => closes,
        Source::Operator | Source::Rule => planned,
    };
    let out = arrives + OFF_THE_TRAIN;
    let (there, left) = if let Some(walk) = &b.walk {
        let there = out + Duration::minutes(walk.minutes.into());
        let to_the_train = by.utc - target(by);
        (there, due - to_the_train - there)
    } else if one_station(a.to.as_ref()?, b.from.as_ref()?) {
        (arrives, due - arrives)
    } else {
        // The last way that is there in time was planned for `planned`.
        let way = b.leave.as_ref()?;
        (
            out + (way.arrives? - way.at),
            way.at + (due - planned) - out,
        )
    };
    Some(Meeting {
        there,
        spare: left.num_seconds().div_euclid(60),
        closes,
    })
}

/// Says of each ride a change leads to how that change stands.
pub fn attach(legs: &mut [Leg]) {
    for (a, b) in pairs(legs) {
        let met = meeting(&legs[a], &legs[b], Duration::zero());
        legs[b].change = met.map(|m| Change {
            spare: m.spare,
            missed: m.missed(),
        });
    }
}
