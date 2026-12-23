//! Which trains: those worth catching from the platform, and, once aboard,
//! the one the owner is on.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use health_api::v1::Doing;

use super::{Before, Catch, HealthNow, Phase, StationWalk};
use crate::tfl::{Arrival, Route, StopOrder};

/// How many trains the card offers.
const CATCHES: usize = 3;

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
/// fewer changes win a tie.
pub fn catches(
    routes: &[Route],
    arrivals: &[Arrival],
    orders: &StopOrders,
    on_platform: DateTime<Utc>,
    walk: &StationWalk,
) -> Vec<Catch> {
    let mut out: Vec<Catch> = routes
        .iter()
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
    out.truncate(CATCHES);
    out
}

/// The train boarded at `at`: the last of `catches` to leave by then (a
/// minute's grace either way for the ride's first fix), else the first.
pub fn boarded(catches: &[Catch], at: DateTime<Utc>) -> Option<Catch> {
    catches
        .iter()
        .filter(|c| c.departs <= at + Duration::minutes(1))
        .max_by_key(|c| c.departs)
        .or(catches.first())
        .cloned()
}

/// When a ride on a train the plan does not have began, to look it up in
/// TfL's timetable: when health saw it begin; else, when none of `catches`
/// had left by `now` (the owner ran for a sooner one), the last plan made
/// with the owner at the station. `None`: the plan's train it is.
pub fn ride_began(
    health: Option<&HealthNow>,
    before: Option<&Before>,
    catches: &[Catch],
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let none_left = catches
        .iter()
        .all(|c| c.departs > now + Duration::minutes(1));
    health
        .filter(|h| h.doing == Doing::Train)
        .map(|h| h.since)
        .or_else(|| {
            before
                .filter(|b| none_left && b.phase == Phase::Station)
                .map(|b| b.planned_at)
        })
}

/// The train of `routes` a ride that began at `began` is on: the one leaving
/// nearest then, by the timetable.
pub fn ridden(routes: &[Route], began: DateTime<Utc>) -> Option<Catch> {
    let r = routes
        .iter()
        .min_by_key(|r| (r.first.departs - began).num_seconds().abs())?;
    Some(Catch {
        line: r.first.line_name.clone(),
        towards: None,
        leave_by: r.first.departs,
        departs: r.first.departs,
        arrives: r.arrives,
        changes: u32::try_from(r.changes).unwrap_or(u32::MAX),
        live: false,
    })
}
