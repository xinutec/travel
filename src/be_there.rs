//! When to be at a leg's station, by the booked time: the operator's advice
//! for this trip, else its general rule, else the departure itself. The Next
//! card shows it, and the leave-time planner works back from it.

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use serde::Serialize;
use ts_rs::TS;

use crate::itinerary::Leg;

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

/// When an operator closes its gates: Eurostar's check-in page, 30 minutes
/// before departure (15 for Premier) in London and Brussels.
struct Gates {
    provider: &'static str,
    zone: &'static str,
    fare: Option<&'static str>,
    minutes: i64,
}

const GATES: &[Gates] = &[
    Gates {
        provider: "Eurostar",
        zone: "Europe/London",
        fare: Some("premier"),
        minutes: 15,
    },
    Gates {
        provider: "Eurostar",
        zone: "Europe/London",
        fare: None,
        minutes: 30,
    },
    Gates {
        provider: "Eurostar",
        zone: "Europe/Brussels",
        fare: Some("premier"),
        minutes: 15,
    },
    Gates {
        provider: "Eurostar",
        zone: "Europe/Brussels",
        fare: None,
        minutes: 30,
    },
];

/// Whether a rule for `provider`, `zone` and `fare` holds for `leg`.
fn holds(leg: &Leg, provider: &str, zone: &str, fare: Option<&str>) -> bool {
    leg.provider.as_deref() == Some(provider)
        && leg.starts.zone.as_deref() == Some(zone)
        && fare.is_none_or(|f| {
            leg.ticket
                .as_deref()
                .is_some_and(|t| t.to_lowercase().contains(f))
        })
}

fn gates(leg: &Leg, booked: DateTime<Utc>) -> Option<DateTime<Utc>> {
    GATES
        .iter()
        .find(|g| holds(leg, g.provider, g.zone, g.fare))
        .map(|g| booked - Duration::minutes(g.minutes))
}

/// How early an operator asks you to be at the station, where it says so in
/// general. The trip's own advice, when an email gave one, always wins.
struct Rule {
    provider: &'static str,
    /// The zone of the station it leaves from.
    zone: &'static str,
    /// Applies only to a fare whose name contains this, any case.
    fare: Option<&'static str>,
    minutes: i64,
    says: &'static str,
}

const RULES: &[Rule] = &[
    // Eurostar's check-in page: London, Standard and Plus 75–90 min, Premier 30;
    // Brussels, Standard and Plus 45–60. The lower bound, as Eurostar's own
    // emails ask for it (10:16 for 11:31).
    Rule {
        provider: "Eurostar",
        zone: "Europe/London",
        fare: Some("premier"),
        minutes: 30,
        says: "Eurostar’s usual for Premier",
    },
    Rule {
        provider: "Eurostar",
        zone: "Europe/London",
        fare: None,
        minutes: 75,
        says: "Eurostar’s usual from London",
    },
    Rule {
        provider: "Eurostar",
        zone: "Europe/Brussels",
        fare: None,
        minutes: 45,
        says: "Eurostar’s usual from Brussels",
    },
    // Paris: the page is unclear (one says "at least 30"); Eurostar's own emails
    // asked for 60 and 65 minutes before 18:02 departures from Gare du Nord.
    Rule {
        provider: "Eurostar",
        zone: "Europe/Paris",
        fare: None,
        minutes: 60,
        says: "Eurostar’s usual from Paris",
    },
];

fn rule(leg: &Leg) -> Option<&'static Rule> {
    RULES
        .iter()
        .find(|r| holds(leg, r.provider, r.zone, r.fare))
}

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
    Some(match rule(leg) {
        Some(r) => BeThere {
            utc: booked - Duration::minutes(r.minutes),
            source: Source::Rule,
            says: Some(r.says.to_string()),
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
