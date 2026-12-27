//! Telling the owner when a train they are taking changes: later, back on
//! time, a new platform, cancelled; and when that breaks the change to the
//! next one, or mends it. Posted to ntfy, which their phone and browser show
//! at once.
//!
//! ⚠ **What is known now is compared with what the owner was last TOLD**, not
//! with what was known a minute ago: a delay creeping 5, 6, 7 minutes says
//! nothing until it has moved [`STEP`] minutes from the last message. What was
//! told is kept per leg (`leg_status.notified`).
//!
//! Before the train leaves, its departure is watched; once it has left, its
//! arrival, starting from what is already known, so leaving 20 minutes late is
//! not told twice as arriving 20 minutes late.

use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::MySqlPool;

use crate::be_there::Source;
use crate::change::{Meeting, leaves, meeting, pairs};
use crate::history::{self, Entry};
use crate::itinerary::{Leg, Place};
use crate::leave::arrives;
use crate::status::Call;

/// How far a delay must move from the last message to be worth another.
pub const STEP: i64 = 5;

/// Which call of the train is being watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Watch {
    #[default]
    Departure,
    Arrival,
}

/// Whether the change after a train is made, from good to bad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum Fits {
    #[default]
    Made,
    /// The owner is there later than they should be, and before its last moment.
    Short,
    Missed,
}

impl Fits {
    fn of(m: &Meeting) -> Self {
        if m.missed() {
            Self::Missed
        } else if m.spare < 0 {
            Self::Short
        } else {
            Self::Made
        }
    }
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
    /// Whether the change after it is made, as last told.
    #[serde(default)]
    pub fits: Fits,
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

/// "12 min", "1 h 05".
fn span(minutes: i64) -> String {
    match minutes / 60 {
        0 => format!("{minutes} min"),
        hours => format!("{hours} h {:02}", minutes % 60),
    }
}

fn name<'a>(leg: &'a Leg, unnamed: &'a str) -> &'a str {
    let named = leg.name.as_deref().or(leg.provider.as_deref());
    named.unwrap_or(unnamed)
}

fn station(place: Option<&Place>) -> &str {
    place.map_or("the station", |p| p.name.as_str())
}

/// The end of a ride that is watched: its departure, and once it has left,
/// its arrival.
struct End<'a> {
    watch: Watch,
    call: &'a Call,
    /// "Leaves Karlsruhe Hbf", "Arrives at Paris Est".
    does: String,
    zone: Option<&'a str>,
}

impl<'a> End<'a> {
    fn of(leg: &'a Leg, now: DateTime<Utc>) -> Option<Self> {
        let status = leg.status.as_ref()?;
        let departure = status.departure.as_ref().map(|call| End {
            watch: Watch::Departure,
            call,
            does: format!("Leaves {}", station(leg.from.as_ref())),
            zone: leg.starts.zone.as_deref(),
        });
        let arrival = status.arrival.as_ref().map(|call| End {
            watch: Watch::Arrival,
            call,
            does: format!("Arrives at {}", station(leg.to.as_ref())),
            zone: leg.ends.zone.as_deref(),
        });
        if leaves(leg).is_some_and(|t| t <= now) {
            arrival.or(departure)
        } else {
            departure.or(arrival)
        }
    }

    /// The delay, when it has moved enough from what was told.
    fn delay(&self, leg: &Leg, told: &mut Told) -> Option<Alert> {
        let minutes = late(self.call)?;
        // What was told of its leaving stands for its arrival, unless that is
        // worse.
        if self.watch != told.watch && minutes < told.late + STEP {
            told.late = minutes;
        }
        if (minutes - told.late).abs() < STEP {
            return None;
        }
        told.late = minutes;
        let expected = clock(self.call.expected?, self.zone);
        let (title, body) = if minutes < STEP {
            (
                format!("{} is on time again", name(leg, "Your train")),
                format!("{} at {expected}.", self.does),
            )
        } else {
            let booked = clock(self.call.scheduled, self.zone);
            (
                format!("{} is {} late", name(leg, "Your train"), span(minutes)),
                format!("{} at {expected} instead of {booked}.", self.does),
            )
        };
        Some(Alert {
            title,
            body,
            priority: 4,
        })
    }

    /// The platform, when it is not the one told, or timetabled.
    fn platform(&self, leg: &Leg, told: &mut Told) -> Option<Alert> {
        let (track, timetabled) = (&self.call.track, &self.call.scheduled_track);
        if self.watch != told.watch {
            told.track = track.clone().or_else(|| timetabled.clone());
            return None;
        }
        let known = told.track.clone().or_else(|| timetabled.clone());
        told.track = track.clone().or_else(|| told.track.take());
        let (track, known) = (track.as_ref()?, known?);
        (*track != known).then(|| Alert {
            title: format!("{}: platform {track}", name(leg, "Your train")),
            body: format!("{} from platform {track}, not {known}.", self.does),
            priority: 4,
        })
    }
}

/// The change from `leg` to `next`, when how it stands is news: worse than was
/// told, or better by [`STEP`] minutes at the least.
fn turn(leg: &Leg, next: &Leg, told: &mut Told) -> Option<Alert> {
    let m = meeting(leg, next, Duration::zero())?;
    let if_later = meeting(leg, next, Duration::minutes(STEP))?;
    let fits = told.fits.clamp(Fits::of(&m), Fits::of(&if_later));
    if fits == told.fits {
        return None;
    }
    told.fits = fits;
    let (this, other) = (name(leg, "Your train"), name(next, "your next train"));
    let end = arrives(leg)?;
    let late = (leg.status.as_ref())
        .and_then(|s| late(s.arrival.as_ref()?))
        .filter(|minutes| *minutes >= STEP)
        .map_or(String::new(), |minutes| format!("{} late, ", span(minutes)));
    let is = format!(
        "{this} is {late}in at {} at {}",
        station(leg.to.as_ref()),
        clock(end, leg.ends.zone.as_deref())
    );
    let (title, body, priority) = match fits {
        Fits::Made => (
            format!("You’ll make {other} after all"),
            format!("{is}, with {} to spare.", span(m.spare)),
            3,
        ),
        Fits::Short => (
            format!("You may miss {other}"),
            format!("{is}. {}", wants(next, &m, end)),
            5,
        ),
        Fits::Missed => (
            format!("You’ll probably miss {other}"),
            format!("{is}. {}", wants(next, &m, end)),
            5,
        ),
    };
    Some(Alert {
        title,
        body,
        priority,
    })
}

/// When the owner is at `next`'s station, off a train in at `end`, and what
/// it wants: "That is Paris Gare du Nord at about 16:12. Eurostar 9998 wants
/// you there by 16:06, and leaves at 17:06."
fn wants(next: &Leg, m: &Meeting, end: DateTime<Utc>) -> String {
    let zone = next.starts.zone.as_deref();
    let across = if m.there == end {
        String::new()
    } else {
        let to = station(next.from.as_ref());
        format!("That is {to} at about {}. ", clock(m.there, zone))
    };
    let closes = clock(m.closes, zone);
    let last = match next.be_there.as_ref() {
        Some(by) if by.source != Source::Departure => {
            let last = by.gates.map_or("leaves", |_| "closes its gates");
            format!("wants you there by {}, and {last}", clock(by.utc, zone))
        }
        _ => "leaves".to_string(),
    };
    format!(
        "{across}{} {last} at {closes}.",
        name(next, "The next train")
    )
}

/// What to tell about `leg` as it now runs, and about the ride it leads to
/// (`onward`), given what was told before; and what will then have been told.
pub fn changes(
    leg: &Leg,
    onward: Option<&Leg>,
    before: &Told,
    now: DateTime<Utc>,
) -> (Vec<Alert>, Told) {
    let mut told = Told {
        cancelled: leg.is_cancelled(),
        ..before.clone()
    };
    if told.cancelled {
        let news = (!before.cancelled).then(|| Alert {
            title: format!("{} is cancelled", name(leg, "Your train")),
            body: format!(
                "{} → {}, as the operator now says.",
                station(leg.from.as_ref()),
                station(leg.to.as_ref())
            ),
            priority: 5,
        });
        return (news.into_iter().collect(), told);
    }
    // Until it is in: from then on the owner sees for themselves.
    let onward = onward.filter(|_| arrives(leg).is_some_and(|end| now < end));
    let turned = onward.and_then(|next| turn(leg, next, &mut told));
    let Some(end) = End::of(leg, now) else {
        return (turned.into_iter().collect(), told);
    };
    let delay = end.delay(leg, &mut told);
    let platform = end.platform(leg, &mut told);
    told.watch = end.watch;
    let delay = match (&turned, onward) {
        // How late it is in, the change's message says already.
        (Some(_), _) if end.watch == Watch::Arrival => None,
        (None, Some(next)) => delay.map(|alert| still_made(alert, leg, next, told.fits)),
        _ => delay,
    };
    let news = [turned, delay, platform].into_iter().flatten().collect();
    (news, told)
}

/// A delay's message, with what the owner asks next: is the change still made?
fn still_made(mut delay: Alert, leg: &Leg, next: &Leg, fits: Fits) -> Alert {
    if let (Fits::Made, Some(m)) = (fits, meeting(leg, next, Duration::zero())) {
        let (next, spare) = (name(next, "your next train"), span(m.spare));
        delay.body += &format!(" You’ll still make {next}, with {spare} to spare.");
    }
    delay
}

/// Tells the owner what changed about each train being followed since they were
/// last told, whether a look-up or an email says so, and records what they now
/// know: nothing of a train unless every message about it went, so the next
/// minute says it. `legs` is the owner's itinerary.
pub async fn tell_due(
    pool: &MySqlPool,
    to: &Ntfy<'_>,
    user: &str,
    now: DateTime<Utc>,
    legs: &[Leg],
) -> Result<usize> {
    let stored: HashMap<String, Option<String>> =
        sqlx::query_as("SELECT leg_key, notified FROM leg_status WHERE user_id = ?")
            .bind(user)
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();
    let onward: HashMap<usize, usize> = pairs(legs).into_iter().collect();
    let mut sent = 0;
    for (i, leg) in legs.iter().enumerate() {
        let Some((key, stored)) = leg.key().and_then(|k| stored.get_key_value(&k)) else {
            continue;
        };
        if !crate::status::poll::followed(leg, now) {
            continue;
        }
        // Never told is the default; a stored value that does not read is a fault.
        let before: Told = match stored {
            Some(json) => serde_json::from_str(json).context("what the owner was last told")?,
            None => Told::default(),
        };
        let next = onward.get(&i).map(|j| &legs[*j]);
        let (news, told) = changes(leg, next, &before, now);
        if told == before {
            continue;
        }
        if let Err(e) = tell(pool, to, user, now, key, &news).await {
            tracing::warn!(leg = %key, "alert not sent: {e:#}");
            continue;
        }
        sent += news.len();
        sqlx::query("UPDATE leg_status SET notified = ? WHERE user_id = ? AND leg_key = ?")
            .bind(serde_json::to_string(&told)?)
            .bind(user)
            .bind(key)
            .execute(pool)
            .await?;
    }
    Ok(sent)
}

async fn tell(
    pool: &MySqlPool,
    to: &Ntfy<'_>,
    user: &str,
    now: DateTime<Utc>,
    about: &str,
    news: &[Alert],
) -> Result<()> {
    for alert in news {
        to.send(alert).await?;
        history::add(pool, user, now, &Entry::Alert { about, alert }).await;
    }
    Ok(())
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
