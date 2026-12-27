//! When to be at a leg's station or airport, by the booked time: the operator's advice
//! for this trip, else its general rule, else the departure itself. The Next
//! card shows it, and the leave-time planner works back from it.

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use serde::Serialize;
use ts_rs::TS;

use crate::itinerary::Leg;
use crate::status::transitous::metres;

/// Where the time comes from, said on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Source {
    /// The operator's own advice for this trip (Eurostar's "Essential info").
    Operator,
    /// An operator's general advice, from [`RULES`].
    Rule,
    /// No advice known: the departure itself.
    Departure,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct BeThere {
    #[ts(type = "string")]
    pub utc: DateTime<Utc>,
    pub source: Source,
    /// How the screen says where a rule's number came from.
    pub says: Option<String>,
    /// When the gates close, where the operator says (Eurostar's check-in),
    /// by the booked time.
    #[ts(type = "string | null")]
    pub gates: Option<DateTime<Utc>>,
}

/// Which legs a line of the tables below is about.
struct About {
    provider: &'static str,
    /// The zone of the station it leaves from; any, when `None`.
    zone: Option<&'static str>,
    /// Only a fare whose name contains this, any case.
    fare: Option<&'static str>,
    /// Only a flight farther than this, in metres.
    beyond: Option<f64>,
}

impl About {
    const fn eurostar(zone: &'static str, fare: Option<&'static str>) -> Self {
        Self {
            provider: "Eurostar",
            zone: Some(zone),
            fare,
            beyond: None,
        }
    }

    const fn swiss(beyond: Option<f64>) -> Self {
        Self {
            provider: crate::swiss::AIRLINE,
            zone: None,
            fare: None,
            beyond,
        }
    }

    fn holds(&self, leg: &Leg) -> bool {
        let far = || {
            let (from, to) = (leg.from.as_ref()?.geo?, leg.to.as_ref()?.geo?);
            Some(metres(from, to))
        };
        leg.provider.as_deref() == Some(self.provider)
            && self
                .zone
                .is_none_or(|z| leg.starts.zone.as_deref() == Some(z))
            && self.fare.is_none_or(|f| {
                leg.ticket
                    .as_deref()
                    .is_some_and(|t| t.to_lowercase().contains(f))
            })
            && self.beyond.is_none_or(|m| far().is_some_and(|d| d > m))
    }
}

/// When an operator closes its gates, in minutes before departure: the first
/// line about a leg holds. Eurostar's check-in page: 30 in London and Brussels,
/// 15 for Premier. SWISS's delay notice: "at least 15 minutes before departure"
/// (its boarding passes say 10).
const GATES: &[(About, i64)] = &[
    (About::eurostar("Europe/London", Some("premier")), 15),
    (About::eurostar("Europe/London", None), 30),
    (About::eurostar("Europe/Brussels", Some("premier")), 15),
    (About::eurostar("Europe/Brussels", None), 30),
    (About::swiss(None), 15),
];

fn gates(leg: &Leg, booked: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let (_, minutes) = GATES.iter().find(|(about, _)| about.holds(leg))?;
    Some(booked - Duration::minutes(*minutes))
}

/// A flight farther than this is a long one: SWISS's from Zürich reach the
/// Canaries and Cairo under it, the Gulf and New York beyond.
const LONG_HAUL: f64 = 4_000_000.0;

/// How early an operator asks you to be there, in minutes, where it says so in
/// general, and how the screen says that. The trip's own advice, when an email
/// gave one, always wins; the first line about a leg holds.
const RULES: &[(About, i64, &str)] = &[
    // Eurostar's check-in page: London, Standard and Plus 75–90 min, Premier 30;
    // Brussels, Standard and Plus 45–60. The lower bound, as Eurostar's own
    // emails ask for it (10:16 for 11:31).
    (
        About::eurostar("Europe/London", Some("premier")),
        30,
        "Eurostar’s usual for Premier",
    ),
    (
        About::eurostar("Europe/London", None),
        75,
        "Eurostar’s usual from London",
    ),
    (
        About::eurostar("Europe/Brussels", None),
        45,
        "Eurostar’s usual from Brussels",
    ),
    // Paris: the page is unclear (one says "at least 30"); Eurostar's own emails
    // asked for 60 and 65 minutes before 18:02 departures from Gare du Nord.
    (
        About::eurostar("Europe/Paris", None),
        60,
        "Eurostar’s usual from Paris",
    ),
    // SWISS's check-in times page: "around 2 hours before departure (short-haul
    // routes) or 3 hours before departure (long-haul routes)".
    (
        About::swiss(Some(LONG_HAUL)),
        180,
        "SWISS’s usual for a long flight",
    ),
    (About::swiss(None), 120, "SWISS’s usual for a short flight"),
];

fn wall(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").ok()
}

/// The operator's advice as an instant. It is a wall time at the departure
/// station, so it shares the departure's offset when it has none of its own.
fn advised(leg: &Leg) -> Option<DateTime<Utc>> {
    let a = &leg.arrive_by;
    if let Some(utc) = a.utc {
        return Some(utc);
    }
    let offset = wall(leg.starts.local.as_deref()?)? - leg.starts.utc?.naive_utc();
    Some((wall(a.local.as_deref()?)? - offset).and_utc())
}

/// When to be at `leg`'s station, by its booked time; `None` without one.
pub fn be_there(leg: &Leg) -> Option<BeThere> {
    let booked = leg.starts.utc?;
    let gates = gates(leg, booked);
    if let Some(utc) = advised(leg) {
        return Some(BeThere {
            utc,
            source: Source::Operator,
            says: None,
            gates,
        });
    }
    let rule = RULES.iter().find(|(about, ..)| about.holds(leg));
    Some(match rule {
        Some((_, minutes, says)) => BeThere {
            utc: booked - Duration::minutes(*minutes),
            source: Source::Rule,
            says: Some((*says).to_string()),
            gates,
        },
        None => BeThere {
            utc: booked,
            source: Source::Departure,
            says: None,
            gates,
        },
    })
}
