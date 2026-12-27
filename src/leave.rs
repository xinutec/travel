//! When to set off for a train's station, to be there by its "be there by"
//! (`be_there.rs`), as Transitous plans it: from where the owner last was
//! (OwnTracks, read from health by `health.rs`); or for a change across town,
//! from the station the train before comes in at, until it has.
//!
//! The plan keeps the leave time and the first ride, never the position.

use std::cmp::Reverse;
use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::MySqlPool;
use ts_rs::TS;

use crate::history::{self, Entry};
use crate::itinerary::{Geo, Leg, Place};
use crate::position::Position;
use crate::state::AppState;
use crate::status::transitous::{Transitous, metres};
use crate::walks::Crossing;

/// Planning starts the day before, hourly; from [`NEAR`], every ten minutes.
/// From a station it starts with the booking, daily: the timetables of a city
/// reach some weeks ahead, and change.
const DAY_BEFORE: Duration = Duration::hours(24);
const NEAR: Duration = Duration::hours(3);
const AGAIN_AHEAD: Duration = Duration::hours(24);
const AGAIN_FAR: Duration = Duration::hours(1);
const AGAIN_NEAR: Duration = Duration::minutes(10);
/// How old a position may be and still say where the owner sets off from:
/// near the time, recent; the day before, where they are this evening will
/// do (OwnTracks reports only hourly at night).
pub const FRESH_NEAR: Duration = Duration::minutes(30);
const FRESH_FAR: Duration = Duration::hours(2);
/// From the station's door to the train, where the operator advises nothing.
const PLATFORM: Duration = Duration::minutes(10);
/// From the train to the station's door.
pub(crate) const OFF_THE_TRAIN: Duration = Duration::minutes(5);
/// Within this of the station, the owner is there: nothing to plan.
pub(crate) const THERE_M: f64 = 300.0;
/// A leg is a journey's first unless an earlier leg ends this soon before it.
pub(crate) const JOURNEY_GAP: Duration = Duration::hours(6);

/// The first ride of the way to the station.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FirstRide {
    /// "Tram 2", "S8": the mode in words and the line.
    pub line: String,
    /// Where it is boarded.
    pub from: String,
    #[ts(type = "string")]
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Leave {
    /// When to set off.
    #[ts(type = "string")]
    pub at: DateTime<Utc>,
    /// When it gets to the station.
    #[serde(default)]
    #[ts(type = "string | null")]
    pub arrives: Option<DateTime<Utc>>,
    /// The first ride, or none when the way is on foot.
    pub ride: Option<FirstRide>,
    /// The rides after the first, by line: where it changes.
    #[serde(default)]
    pub then: Vec<String>,
    /// When to set off by car instead, and when it gets there: the drive
    /// alone, no parking or dropping off.
    #[serde(default)]
    #[ts(type = "string | null")]
    pub by_car: Option<DateTime<Utc>>,
    #[serde(default)]
    #[ts(type = "string | null")]
    pub car_arrives: Option<DateTime<Utc>>,
    /// Until when it is worth showing (the way home: three hours after the
    /// train arrives); the screen shows it until then, set by the server.
    #[serde(default)]
    #[ts(type = "string | null")]
    pub until: Option<DateTime<Utc>>,
    /// When it was planned, and when the owner was seen where it starts (the
    /// same, for a station): a plan is as good as where it started.
    #[ts(type = "string")]
    pub planned_at: DateTime<Utc>,
    #[ts(type = "string")]
    pub position_at: DateTime<Utc>,
}

fn instant(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// How Transitous says a leg is travelled (MOTIS's `Mode`), read once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Mode {
    Walk,
    Bike,
    Car,
    Rental,
    Tram,
    Subway,
    Bus,
    Coach,
    Ferry,
    Funicular,
    AerialLift,
    /// Every kind of train.
    #[serde(other)]
    Rail,
}

impl Mode {
    /// The mode in words, or `None` for a leg that is no ride.
    fn word(self) -> Option<&'static str> {
        match self {
            Mode::Walk | Mode::Bike | Mode::Car | Mode::Rental => None,
            Mode::Tram => Some("Tram"),
            Mode::Subway => Some("Metro"),
            Mode::Bus | Mode::Coach => Some("Bus"),
            Mode::Ferry => Some("Ferry"),
            Mode::Funicular | Mode::AerialLift => Some("Lift"),
            Mode::Rail => Some("Train"),
        }
    }
}

fn is_car(leg: &Value) -> bool {
    leg.get("mode")
        .and_then(|m| Mode::deserialize(m).ok())
        .is_some_and(|m| m == Mode::Car)
}

/// What a ride's line is called: "Tram 2", "S8", "RER D". A number says nothing
/// without its mode, nor a letter; a train's letter is its network's.
fn line(leg: &Value, mode: Mode) -> Option<String> {
    let word = mode.word()?;
    let text = |key| leg.get(key).and_then(Value::as_str);
    // The other name of an ICE is "79", of a Eurostar "FRPNO -> GBSPX".
    let name = text("displayName")
        .or_else(|| text("routeShortName"))
        .unwrap_or("");
    let network = text("agencyName").filter(|a| mode == Mode::Rail && !a.is_empty());
    Some(match name.chars().next() {
        None => word.to_string(),
        Some(c) if c.is_ascii_digit() => format!("{word} {name}"),
        Some(_) if name.len() == 1 => format!("{} {name}", network.unwrap_or(word)),
        Some(_) => name.to_string(),
    })
}

fn ride(leg: &Value) -> Option<FirstRide> {
    Some(FirstRide {
        line: line(leg, Mode::deserialize(leg.get("mode")?).ok()?)?,
        from: leg.pointer("/from/name")?.as_str()?.to_string(),
        at: instant(leg.get("startTime")?)?,
    })
}

/// When to be at the station for the plan: "be there by", or where nothing
/// is advised and that is the departure itself, [`PLATFORM`] before it.
pub fn target(by: &crate::be_there::BeThere) -> DateTime<Utc> {
    match by.source {
        crate::be_there::Source::Departure => by.utc - PLATFORM,
        _ => by.utc,
    }
}

/// A delay moves the plan only past this: delays change, and a train that is
/// 20 minutes late may make up 15.
const DELAY_MOVES: Duration = Duration::hours(1);

/// How far the plan moves for `leg`'s delay: all of it once the departure is
/// more than [`DELAY_MOVES`] late, else nothing.
pub fn delay_moves(leg: &Leg) -> Duration {
    let late = leg
        .status
        .as_ref()
        .and_then(|s| s.departure.as_ref())
        .and_then(|d| Some(d.expected? - d.scheduled))
        .unwrap_or_else(Duration::zero);
    if late > DELAY_MOVES {
        late
    } else {
        Duration::zero()
    }
}

/// One way in a Transitous plan answer.
struct Way {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    car: bool,
    rides: Vec<FirstRide>,
}

impl Way {
    fn changes(&self) -> usize {
        self.rides.len().saturating_sub(1)
    }
}

/// The ways in a plan answer, its itineraries and its direct ones; a way with
/// a cancelled ride is none.
fn ways(plan: &Value) -> Vec<Way> {
    ["itineraries", "direct"]
        .iter()
        .filter_map(|k| plan.get(*k)?.as_array())
        .flatten()
        .filter_map(|it| {
            let legs = it.get("legs")?.as_array()?;
            // Only a ride can be cancelled: Transitous marks walks between
            // two rides `cancelled` too, which says nothing about the way.
            let cancelled = legs.iter().any(|l| {
                ride(l).is_some() && l.get("cancelled").and_then(Value::as_bool) == Some(true)
            });
            (!cancelled).then_some(())?;
            Some(Way {
                start: instant(it.get("startTime")?)?,
                end: instant(it.get("endTime")?)?,
                car: legs.iter().any(is_car),
                rides: legs.iter().filter_map(ride).collect(),
            })
        })
        .collect()
}

/// A plan from the chosen way and drive.
fn leave_by(
    way: Way,
    drive: Option<&Way>,
    planned_at: DateTime<Utc>,
    position_at: DateTime<Utc>,
) -> Leave {
    let mut rides = way.rides.into_iter();
    Leave {
        at: way.start,
        arrives: Some(way.end),
        ride: rides.next(),
        then: rides.map(|r| r.line).collect(),
        by_car: drive.map(|d| d.start),
        car_arrives: drive.map(|d| d.end),
        until: None,
        planned_at,
        position_at,
    }
}

/// How much later a way with more changes must set off, or how much sooner
/// arrive, to be preferred.
const CHANGES_WORTH: Duration = Duration::minutes(5);

/// The latest way to set off that still arrives by `by`: of Transitous's
/// itineraries and its walk-only answer, the one that starts last, unless one
/// with fewer changes starts within [`CHANGES_WORTH`] of it; and apart from
/// it, the latest drive.
pub fn pick(
    plan: &Value,
    by: DateTime<Utc>,
    planned_at: DateTime<Utc>,
    position_at: DateTime<Utc>,
) -> Option<Leave> {
    let ways: Vec<Way> = ways(plan).into_iter().filter(|w| w.end <= by).collect();
    let drive = ways.iter().filter(|w| w.car).max_by_key(|w| w.start);
    let latest = ways.iter().filter(|w| !w.car).map(|w| w.start).max()?;
    let way = ways
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.car && w.start >= latest - CHANGES_WORTH)
        // On a tie, the one with a ride: walking is the fallback.
        .min_by_key(|(_, w)| (w.changes(), Reverse(w.start), w.rides.is_empty()))
        .map(|(i, _)| i)?;
    let drive = drive.map(|d| Way {
        rides: Vec::new(),
        ..*d
    });
    let mut ways = ways;
    Some(leave_by(
        ways.swap_remove(way),
        drive.as_ref(),
        planned_at,
        position_at,
    ))
}

/// The way that arrives first, of those setting off from `after`: a way with
/// fewer rides wins unless another arrives [`CHANGES_WORTH`] sooner. Apart
/// from it, the first drive. For the way home after the last train.
pub fn pick_soonest(
    plan: &Value,
    after: DateTime<Utc>,
    planned_at: DateTime<Utc>,
    position_at: DateTime<Utc>,
) -> Option<Leave> {
    let ways: Vec<Way> = ways(plan)
        .into_iter()
        .filter(|w| w.start >= after)
        .collect();
    let drive = ways
        .iter()
        .filter(|w| w.car)
        .min_by_key(|w| w.end)
        .map(|d| Way {
            rides: Vec::new(),
            ..*d
        });
    let first = ways.iter().filter(|w| !w.car).map(|w| w.end).min()?;
    let way = ways
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.car && w.end <= first + CHANGES_WORTH)
        .min_by_key(|(_, w)| (w.rides.len(), w.end))
        .map(|(i, _)| i)?;
    let mut ways = ways;
    Some(leave_by(
        ways.swap_remove(way),
        drive.as_ref(),
        planned_at,
        position_at,
    ))
}

/// The stored plans, by leg key.
pub async fn stored(pool: &MySqlPool, user: &str) -> Result<HashMap<String, Leave>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT leg_key, plan FROM leg_leave WHERE user_id = ? AND plan IS NOT NULL",
    )
    .bind(user)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(k, j)| {
            let l = serde_json::from_str(&j).with_context(|| format!("stored leave of {k}"))?;
            Ok((k, l))
        })
        .collect()
}

/// Where the way to a leg's station starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Start {
    /// Where the owner is.
    Owner,
    /// The station the train before comes in at.
    Station(Geo),
}

/// Whether the owner sets off for `leg` from where they are at `now`: it
/// begins a journey, or what comes before it on the same one, ending within
/// [`JOURNEY_GAP`] of it, is over.
fn reached(leg: &Leg, legs: &[Leg], now: DateTime<Utc>) -> bool {
    let Some(start) = leg.starts.instant() else {
        return false;
    };
    legs.iter()
        .filter(|o| !o.is_cancelled())
        .filter_map(|o| Some((o, arrives(o)?)))
        .filter(|(o, end)| {
            let booked = o.ends.instant().unwrap_or(*end);
            booked <= start && start - booked.max(*end) < JOURNEY_GAP
        })
        .all(|(_, end)| end <= now)
}

/// The legs to plan the way to at `now`, and where it starts. A journey's
/// first, and a connection once the train before it has arrived, from where
/// the owner is, who may have left the station meanwhile (a café in Paris
/// between two trains). Until then, a connection from another station too far
/// to walk to (`far`, see `walks::far`), from the one they come in at.
pub fn plannable<'a>(
    legs: &'a [Leg],
    far: &[Crossing],
    now: DateTime<Utc>,
) -> Vec<(&'a Leg, Start)> {
    legs.iter()
        .enumerate()
        .filter_map(|(i, leg)| {
            if reached(leg, legs, now) {
                return Some((leg, Start::Owner));
            }
            let crossing = far.iter().find(|c| c.onward == i)?;
            Some((leg, Start::Station(crossing.from_at)))
        })
        .collect()
}

/// When a leg arrives: as expected, else as booked.
pub fn arrives(leg: &Leg) -> Option<DateTime<Utc>> {
    leg.status
        .as_ref()
        .and_then(|s| s.arrival.as_ref())
        .map(|c| c.expected.unwrap_or(c.scheduled))
        .or_else(|| leg.ends.instant())
}

/// Whether a plan from `start` for a leg due at `by` should be made now, `last`
/// being when the previous one was.
pub fn due(
    by: DateTime<Utc>,
    start: Start,
    last: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    let again = if now >= by - NEAR {
        AGAIN_NEAR
    } else if now >= by - DAY_BEFORE {
        AGAIN_FAR
    } else if start == Start::Owner {
        // Where the owner is today says nothing of that day.
        return false;
    } else {
        AGAIN_AHEAD
    };
    now < by && last.is_none_or(|l| now - l >= again)
}

/// Whether a position taken at `taken` still says where the owner sets off
/// from, for a plan due at `by`.
pub fn fresh(by: DateTime<Utc>, taken: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - taken
        <= if now >= by - NEAR {
            FRESH_NEAR
        } else {
            FRESH_FAR
        }
}

/// Keeps a leg's plan; none is "planned, and nothing to say".
async fn keep(
    pool: &MySqlPool,
    user: &str,
    key: &str,
    plan: Option<&Leave>,
    now: DateTime<Utc>,
) -> Result<()> {
    history::add(pool, user, now, &Entry::Leave { leg: key, plan }).await;
    sqlx::query(
        "INSERT INTO leg_leave (user_id, leg_key, plan, planned_at) VALUES (?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE plan = VALUES(plan), planned_at = VALUES(planned_at)",
    )
    .bind(user)
    .bind(key)
    .bind(plan.map(serde_json::to_string).transpose()?)
    .bind(now.naive_utc())
    .execute(pool)
    .await?;
    Ok(())
}

/// Whether the owner is at `leg`'s boarding station for it now: a fresh
/// position within [`THERE_M`] of it, in the hours ([`NEAR`]) before the train
/// leaves. When so, the time of that position, so a copy kept offline can tell
/// how old the answer is.
pub fn here(leg: &Leg, pos: Option<Position>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let pos = pos?;
    let station = leg.from.as_ref()?.geo?;
    let leaves = leg.starts.instant()? + delay_moves(leg);
    let near = now < leaves && now >= leaves - NEAR;
    (near && metres(pos.at, station) <= THERE_M && now - pos.taken <= FRESH_NEAR)
        .then_some(pos.taken)
}

/// The last way from `at`, where the owner was seen when `seen`, to `station`
/// that is there by `by`. None when `at` is the station, or no way is in time.
async fn way(
    client: &Transitous<'_>,
    (at, seen): (Geo, DateTime<Utc>),
    station: &Place,
    by: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<Option<Leave>> {
    let Some(station) = client.boarding(station).await? else {
        return Ok(None);
    };
    if metres(at, station) <= THERE_M {
        return Ok(None);
    }
    Ok(pick(&client.plan(at, station, by).await?, by, now, seen))
}

/// Plans the way to each station the owner has to get to ([`plannable`]), when
/// it is due. Returns how many were planned.
/// `legs` is the owner's itinerary: the minute loop builds one per tick for all
/// its steps.
pub async fn plan_due(
    app: &AppState,
    user: &str,
    now: DateTime<Utc>,
    legs: &[Leg],
) -> Result<usize> {
    let pos = crate::position::last(&app.pool, user).await?;
    let far = crate::walks::far(legs, &crate::walks::known(&app.pool).await?);
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let planned: HashMap<String, NaiveDateTime> =
        sqlx::query_as("SELECT leg_key, planned_at FROM leg_leave WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.pool)
            .await?
            .into_iter()
            .collect();
    let mut done = 0;
    for (leg, start) in plannable(legs, &far, now) {
        let (Some(key), Some(by), Some(station)) =
            (leg.key(), leg.be_there.as_ref(), leg.from.as_ref())
        else {
            continue;
        };
        let last = planned.get(&key).map(NaiveDateTime::and_utc);
        let by = target(by) + delay_moves(leg);
        let from = match (start, pos) {
            (Start::Station(at), _) => (at, now),
            (Start::Owner, None) => continue,
            (Start::Owner, Some(pos)) => {
                // At the station, up to the train itself: a plan still shown is
                // cleared, even once planning has stopped.
                if here(leg, Some(pos), now).is_some() && leg.leave.is_some() {
                    keep(&app.pool, user, &key, None, now).await?;
                    done += 1;
                    continue;
                }
                (pos.at, pos.taken)
            }
        };
        if leg.is_cancelled() || !due(by, start, last, now) || !fresh(by, from.1, now) {
            continue;
        }
        match way(&client, from, station, by, now).await {
            // There already, or no way in time, is stored as no plan: an old
            // plan would mislead, and asking again every minute is not fair use.
            Ok(plan) => {
                keep(&app.pool, user, &key, plan.as_ref(), now).await?;
                done += 1;
            }
            // This one again next minute; it does not hold up the others.
            Err(e) => tracing::warn!(leg = %key, "way to the station not planned: {e:#}"),
        }
    }
    Ok(done)
}

/// Tells the owner it is time to leave, for each planned way they are free to
/// set off on ([`reached`]) where it is (`alerts::leave_now`), and records the
/// leave time told. A failed message is not recorded: the next minute tries
/// again.
/// `legs` is the owner's itinerary.
pub async fn tell_due(
    app: &AppState,
    to: &crate::alerts::Ntfy<'_>,
    user: &str,
    now: DateTime<Utc>,
    legs: &[Leg],
) -> Result<usize> {
    let told: HashMap<String, Option<NaiveDateTime>> =
        sqlx::query_as("SELECT leg_key, told_for FROM leg_leave WHERE user_id = ?")
            .bind(user)
            .fetch_all(&app.pool)
            .await?
            .into_iter()
            .collect();
    let mut sent = 0;
    for leg in legs {
        let (Some(key), Some(plan), Some(by)) = (leg.key(), &leg.leave, &leg.be_there) else {
            continue;
        };
        if !reached(leg, legs, now) {
            continue;
        }
        let before = told.get(&key).copied().flatten().map(|t| t.and_utc());
        let Some((alert, told)) = crate::alerts::leave_now(leg, plan, by, before, now) else {
            continue;
        };
        to.send(&alert).await?;
        let entry = Entry::Alert {
            about: &key,
            alert: &alert,
        };
        history::add(&app.pool, user, now, &entry).await;
        sqlx::query("UPDATE leg_leave SET told_for = ? WHERE user_id = ? AND leg_key = ?")
            .bind(told.map(|t| t.naive_utc()))
            .bind(user)
            .bind(&key)
            .execute(&app.pool)
            .await?;
        sent += 1;
    }
    Ok(sent)
}
