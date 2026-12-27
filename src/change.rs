//! A change of trains: the ride a ride leads to on the same journey, and the
//! minutes left over between the two, which the screens say ([`Leg::spare`]).

use chrono::{DateTime, Duration, Utc};

use crate::be_there::Source;
use crate::itinerary::{Leg, Place};
use crate::leave::{JOURNEY_GAP, OFF_THE_TRAIN, THERE_M, arrives, delay_moves, target};
use crate::status::transitous::metres;

/// When a leg leaves: as expected, else as booked.
fn leaves(leg: &Leg) -> Option<DateTime<Utc>> {
    leg.status
        .as_ref()
        .and_then(|s| s.departure.as_ref())
        .map(|c| c.expected.unwrap_or(c.scheduled))
        .or_else(|| leg.starts.instant())
}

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

/// The minutes left over at the change from `a` to `b`: from `a`'s arrival as
/// expected, by the way across town where `b` leaves from another station, to
/// when the owner is due there. Below zero, it is too short. `None` where the
/// way across is not known.
pub fn spare(a: &Leg, b: &Leg) -> Option<i64> {
    let arrives = arrives(a)?;
    let by = b.be_there.as_ref()?;
    // Due as advised for it, or else when it leaves as things stand.
    let planned = by.utc + delay_moves(b);
    let due = match by.source {
        Source::Departure => leaves(b)?,
        Source::Operator | Source::Rule => planned,
    };
    let out = arrives + OFF_THE_TRAIN;
    let left = if let Some(walk) = &b.walk {
        let to_the_train = by.utc - target(by);
        due - to_the_train - Duration::minutes(walk.minutes.into()) - out
    } else if one_station(a.to.as_ref()?, b.from.as_ref()?) {
        due - arrives
    } else {
        // The last way that is there in time was planned for `planned`.
        b.leave.as_ref()?.at + (due - planned) - out
    };
    Some(left.num_seconds().div_euclid(60))
}

/// Gives each ride a change leads to its minutes to spare.
pub fn attach(legs: &mut [Leg]) {
    for (a, b) in pairs(legs) {
        legs[b].spare = spare(&legs[a], &legs[b]);
    }
}
