//! Which trains: those worth catching from the platform, and, once aboard,
//! the one the owner is on.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};

use super::{Catch, StationWalk};
use crate::tfl::{Arrival, Route, StopOrder};

/// How many trains the screen offers.
const CATCHES: usize = 3;

/// Nobody waits longer for a train. When nothing runs (Christmas Day), TfL's
/// planner answers with the next day's.
const LONGEST_WAIT: Duration = Duration::hours(2);

/// Each line's stop order, by line id and direction.
pub type StopOrders = HashMap<(String, String), StopOrder>;

/// Whether `a` goes as far as `r`'s first ride is taken: not when its line's
/// stop order says it ends before; yes when that cannot be told.
fn goes_far_enough(orders: &StopOrders, r: &Route, a: &Arrival) -> bool {
    let (Some(end), Some(order)) = (
        &a.destination,
        orders.get(&(a.line.clone(), a.direction.clone())),
    ) else {
        return true;
    };
    order.reaches(&r.first.stop, &r.first.alights, end) != Some(false)
}

/// The trains worth catching from the platform at `on_platform`: for each
/// route, the live train on its line and direction nearest its timetabled one
/// (the timetable's when the board has none), moved to the office by the same
/// difference. A train the board says ends short of where the ride is left is
/// not that route's; one whose end is unknown may be. Soonest there first;
/// fewer changes win a tie, and one that leaves earlier only to arrive later
/// is no choice at all.
pub fn catches(
    routes: &[Route],
    arrivals: &[Arrival],
    orders: &StopOrders,
    on_platform: DateTime<Utc>,
    walk: &StationWalk,
) -> Vec<Catch> {
    let mut out: Vec<Catch> = routes
        .iter()
        .filter(|r| r.first.departs <= on_platform + LONGEST_WAIT)
        .filter_map(|r| {
            // The live train this route's timetabled one is: on its line and
            // direction, catchable, and nearest the time the planner gave.
            let board = arrivals
                .iter()
                .filter(|a| {
                    a.line == r.first.line
                        && a.direction == r.first.direction
                        && a.expected >= on_platform
                        && goes_far_enough(orders, r, a)
                })
                .min_by_key(|a| (a.expected - r.first.departs).num_seconds().abs());
            let (departs, towards, live) = match board {
                Some(a) => (
                    a.expected,
                    Some(a.towards.clone()).filter(|t| !t.is_empty()),
                    true,
                ),
                None if r.first.departs >= on_platform => (r.first.departs, None, false),
                None => return None,
            };
            Some(Catch {
                line: r.first.line_name.clone(),
                towards,
                leave_by: departs - walk.leaving(),
                departs,
                arrives: r.arrives + (departs - r.first.departs),
                changes: u32::try_from(r.changes).unwrap_or(u32::MAX),
                live,
            })
        })
        .collect();
    out.sort_by_key(|c| (c.arrives, c.changes));
    out.dedup_by(|a, b| a.line == b.line && a.departs == b.departs);
    let all = out.clone();
    out.retain(|c| !all.iter().any(|better| beats(better, c)));
    out.truncate(CATCHES);
    out
}

/// Whether `a` leaves no earlier than `b` and is there no later, and one of
/// the two is better.
fn beats(a: &Catch, b: &Catch) -> bool {
    a.leave_by >= b.leave_by
        && a.arrives <= b.arrives
        && (a.leave_by, b.arrives) > (b.leave_by, a.arrives)
}

/// The train the owner is on, the ride having begun at `began`. The board
/// drops a train as it leaves, so it is told by the plan's first: as long a
/// ride, from then. Which train it was is not known, so neither is its end.
pub fn boarded(catches: &[Catch], began: DateTime<Utc>) -> Option<Catch> {
    let next = catches.first()?;
    Some(Catch {
        towards: None,
        leave_by: began,
        departs: began,
        arrives: next.arrives + (began - next.departs),
        live: false,
        ..next.clone()
    })
}
