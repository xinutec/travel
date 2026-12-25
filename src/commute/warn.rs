//! Telling the owner when their way is in trouble, before it costs them:
//! once, and once more when it clears. On a normal day, nothing, so silence
//! means all is well.
//!
//! What is told is what to do. Another message comes only when that changes:
//! a line going from delayed to suspended says nothing new to someone already
//! told to take another.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use chrono_tz::Europe::London;
use serde::{Deserialize, Serialize};

use super::{Bound, Catch, Commute, Phase, Trouble};
use crate::alerts::Alert;

/// On the way to work, not before this: sooner, a message would wake more than
/// it would help.
const FROM: NaiveTime = NaiveTime::from_hms_opt(7, 30, 0).expect("a time of day");

/// Trouble is told once it has stood this long, and its end likewise: TfL's
/// answers flicker.
const STANDS: Duration = Duration::minutes(3);
const CLEARS: Duration = Duration::minutes(10);

/// A way this much longer than usual is trouble in itself, whatever the lines
/// say.
const MUCH_LONGER_MIN: i64 = 20;

/// What is wrong with the way, and so what to do about it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wrong<'a> {
    /// Nothing leaves for hours.
    NoTrain(Option<&'a Trouble>),
    /// A line is in serious trouble where the owner rides it; `take` is the
    /// soonest there all the same, on that line or another.
    Line { bad: &'a Trouble, take: &'a Catch },
    /// The lines run, and it takes far longer.
    Longer(&'a Catch),
}

impl Wrong<'_> {
    /// What the owner should do, which is what a message is for.
    fn advice(&self) -> String {
        match self {
            Wrong::NoTrain(_) => "stay".into(),
            Wrong::Line { take, .. } => format!("take {}", take.line),
            Wrong::Longer(_) => "allow longer".into(),
        }
    }
}

/// What is wrong with the way as it is planned, if anything is. Unknown is
/// not wrong: without TfL's line status nothing is claimed of a line.
pub fn wrong(c: &Commute) -> Option<Wrong<'_>> {
    let bad = c.troubles.iter().flatten().find(|t| t.serious && t.yours);
    let Some(take) = c.catches.first() else {
        return Some(Wrong::NoTrain(bad));
    };
    if let Some(bad) = bad {
        return Some(Wrong::Line { bad, take });
    }
    c.longer_min
        .is_some_and(|m| m >= MUCH_LONGER_MIN)
        .then_some(Wrong::Longer(take))
}

/// What was noticed and told of one way on one day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Warned {
    day: NaiveDate,
    /// The advice as it stands (`None`: nothing is wrong), and since when.
    now: Option<String>,
    since: DateTime<Utc>,
    /// The advice last told, until its end is.
    told: Option<String>,
}

/// A message to send, and what will then have been told.
#[derive(Debug, Clone, PartialEq)]
pub struct Warning {
    pub alert: Alert,
    pub then: Warned,
}

/// Takes in this minute's plan: what is now noticed, and the message due, if
/// one is. The message is recorded as told only by keeping its `then`, once
/// it has gone.
pub fn notice(before: Option<&Warned>, c: &Commute) -> (Warned, Option<Warning>) {
    let now = c.planned_at;
    let day = now.with_timezone(&London).date_naive();
    let wrong = wrong(c);
    let advice = wrong.map(|w| w.advice());
    let before = before.filter(|b| b.day == day);
    let told = before.and_then(|b| b.told.clone());
    let since = before.filter(|b| b.now == advice).map_or(now, |b| b.since);
    let noticed = Warned {
        day,
        now: advice.clone(),
        since,
        told: told.clone(),
    };
    let stood = now - since;
    let alert = match wrong {
        _ if advice == told || !listening(c, now) => None,
        Some(w) if stood >= STANDS => Some(say(w, c)),
        None if stood >= CLEARS => Some(clear(c)),
        _ => None,
    };
    let warning = alert.map(|alert| Warning {
        alert,
        then: Warned {
            told: advice,
            ..noticed.clone()
        },
    });
    (noticed, warning)
}

/// Whether the owner can use a message now: to work, from the morning until
/// they are on a train; home, once they have left, as an evening's trouble
/// may be over long before they go.
fn listening(c: &Commute, now: DateTime<Utc>) -> bool {
    match (c.bound, c.phase) {
        (_, Phase::Aboard) | (Bound::Home, Phase::Start) => false,
        (_, Phase::Way | Phase::Station) => true,
        (Bound::Work, Phase::Start) => now.with_timezone(&London).time() >= FROM,
    }
}

fn say(wrong: Wrong<'_>, c: &Commute) -> Alert {
    let (title, body) = match wrong {
        Wrong::NoTrain(bad) => (
            match c.bound {
                Bound::Work => "No trains to work".to_string(),
                Bound::Home => "No trains home".to_string(),
            },
            match bad {
                Some(b) => format!("{}. TfL offers nothing for hours.", headline(b)),
                None => format!("TfL offers nothing from {} for hours.", c.station),
            },
        ),
        Wrong::Line { bad, take } => {
            let same = take.line == bad.line;
            let lead = if same {
                "Still the quickest".to_string()
            } else {
                format!("Take the {}", take.line)
            };
            (headline(bad), format!("{lead}: {}.", go(take, c)))
        }
        Wrong::Longer(take) => (
            "A slow way today".to_string(),
            format!("The {} is the quickest: {}.", take.line, go(take, c)),
        ),
    };
    Alert {
        title,
        body,
        priority: 4,
    }
}

fn clear(c: &Commute) -> Alert {
    let body = c.catches.first().map_or(String::new(), |take| {
        format!("The {}: {}.", take.line, go(take, c))
    });
    Alert {
        title: "Your way is clear again".into(),
        body,
        priority: 3,
    }
}

/// "Metropolitan: part suspended".
fn headline(t: &Trouble) -> String {
    format!("{}: {}", t.line, t.status.to_lowercase())
}

/// "leave by 08:04, at work 09:16, 15 min longer than usual".
fn go(take: &Catch, c: &Commute) -> String {
    let clock = |t: DateTime<Utc>| t.with_timezone(&London).format("%H:%M");
    let when = match c.phase {
        Phase::Start => format!("leave by {}", clock(take.leave_by)),
        _ => format!("it leaves at {}", clock(take.departs)),
    };
    let there = match c.bound {
        Bound::Work => "at work",
        Bound::Home => "home",
    };
    let longer = c
        .longer_min
        .map_or(String::new(), |m| format!(", {m} min longer than usual"));
    format!("{when}, {there} {}{longer}", clock(take.arrives))
}
