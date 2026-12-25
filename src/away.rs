//! Times away: which legs are one trip, and what it is called. A trip is named
//! after the place farthest from home it went to, which is what people say of
//! one; a concert at home is a trip of its own, named by itself.

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::Serialize;
use ts_rs::TS;

use crate::itinerary::{Geo, Kind, Leg, Place, When};
use crate::status::transitous::metres;

/// The time away a leg is part of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct TripRef {
    /// The day it begins (`YYYY-MM-DD`), and which of that day's when several.
    pub id: String,
    /// "Venice", "Japan", or what a booking at home is: "The Example Players".
    pub title: String,
}

/// A station or an airport this near home is home's: an airport is often well
/// outside its city.
const HOME_M: f64 = 70_000.0;

/// While away, a booking this soon after the last is of the same trip.
const NEXT: Duration = Duration::days(10);

/// A ride back from where the last one ended is, this much later still.
const BACK: Duration = Duration::days(60);

/// Nights somewhere no booked ride reached, for the trip to be named after it.
const NIGHTS: i64 = 2;

/// Gives each dated leg its trip. `legs` in any order; `home` is where the
/// owner lives, and without it a trip ends where its first ride began.
pub fn name(legs: &mut [Leg], home: Option<Geo>) {
    let mut order: Vec<(NaiveDateTime, usize)> = legs
        .iter()
        .enumerate()
        .filter_map(|(i, l)| Some((wall(&l.starts)?, i)))
        .collect();
    order.sort();
    let mut groups: Vec<Group> = Vec::new();
    for (starts, i) in order {
        let leg = &legs[i];
        match groups.last_mut() {
            Some(g) if g.takes(leg, starts, home) => g.add(i, leg, starts, home),
            _ => {
                let mut g = Group::new(leg, starts);
                g.add(i, leg, starts, home);
                groups.push(g);
            }
        }
    }
    let mut begun: Vec<NaiveDate> = Vec::new();
    for g in groups {
        let nth = begun.iter().filter(|d| **d == g.day).count() + 1;
        begun.push(g.day);
        let of: Vec<&Leg> = g.legs.iter().map(|i| &legs[*i]).collect();
        let trip = TripRef {
            id: match nth {
                1 => g.day.to_string(),
                n => format!("{}-{n}", g.day),
            },
            title: title(&of, &g, home),
        };
        for i in g.legs {
            legs[i].trip = Some(trip.clone());
        }
    }
}

/// A trip being gathered.
struct Group {
    legs: Vec<usize>,
    /// The day it begins, and the day its latest leg does.
    day: NaiveDate,
    latest: NaiveDate,
    /// When its last leg ends.
    until: NaiveDateTime,
    /// The town its first ride left from: home, when home is not known.
    from: Option<String>,
    /// The town the owner is in, after the last ride.
    at: Option<String>,
    /// They are home again, or never left.
    home: bool,
}

impl Group {
    fn new(leg: &Leg, starts: NaiveDateTime) -> Group {
        Group {
            legs: Vec::new(),
            day: starts.date(),
            latest: starts.date(),
            until: starts,
            from: leg.from.as_ref().and_then(|p| p.town.clone()),
            at: None,
            home: true,
        }
    }

    /// Whether `leg` goes on with this trip.
    fn takes(&self, leg: &Leg, starts: NaiveDateTime, home: Option<Geo>) -> bool {
        if starts.date() == self.latest {
            return true;
        }
        let sets_off = rides(leg) && leg.from.as_ref().is_some_and(|p| self.is_home(p, home));
        if self.home || sets_off {
            return false;
        }
        let gap = starts - self.until;
        let from = leg.from.as_ref().and_then(|p| p.town.as_ref());
        gap <= NEXT || (gap <= BACK && from.is_some() && from == self.at.as_ref())
    }

    fn add(&mut self, i: usize, leg: &Leg, starts: NaiveDateTime, home: Option<Geo>) {
        self.legs.push(i);
        self.latest = starts.date();
        self.until = self.until.max(wall(&leg.ends).unwrap_or(starts));
        if rides(leg)
            && let Some(to) = &leg.to
        {
            self.home = self.is_home(to, home);
            self.at.clone_from(&to.town);
        } else if leg.kind == Kind::Lodging {
            self.home = false;
        }
    }

    fn is_home(&self, p: &Place, home: Option<Geo>) -> bool {
        match (p.geo, home) {
            (Some(p), Some(h)) => metres(p, h) <= HOME_M,
            _ => p.town.is_some() && p.town == self.from,
        }
    }
}

/// Going somewhere, rather than being there.
fn rides(leg: &Leg) -> bool {
    matches!(leg.kind, Kind::Train | Kind::Bus | Kind::Flight)
}

/// A moment by the clock where it happens; a day alone is its midnight.
fn wall(w: &When) -> Option<NaiveDateTime> {
    let Some(local) = &w.local else {
        return w.utc.map(|t| t.naive_utc());
    };
    NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M")
        .ok()
        .or_else(|| Some(local.parse::<NaiveDate>().ok()?.and_time(NaiveTime::MIN)))
}

fn title(legs: &[&Leg], g: &Group, home: Option<Geo>) -> String {
    let away: Vec<&Place> = legs
        .iter()
        .filter(|l| rides(l))
        .flat_map(|l| [&l.from, &l.to])
        .flatten()
        .filter(|p| p.town.is_some() && !g.is_home(p, home))
        .collect();
    let stays: Vec<&&Leg> = legs.iter().filter(|l| l.kind == Kind::Lodging).collect();
    if let Some(country) = slept_beyond(&stays, &away) {
        return country.to_string();
    }
    let far = |p: &&&Place| p.geo.zip(home).map_or(0, |(p, h)| metres(p, h) as i64);
    // Of places equally far (or none placed), the first gone to.
    let farthest = away.iter().rev().max_by_key(far);
    if let Some(town) = farthest.and_then(|p| p.town.as_ref()) {
        return town.clone();
    }
    // No ride: by where they slept, else by what it was.
    let hotels: Vec<&str> = stays.iter().filter_map(|l| l.name.as_deref()).collect();
    let country = stays
        .first()
        .and_then(|l| l.to.as_ref()?.country.as_deref());
    match (hotels.first(), country) {
        (Some(first), Some(country)) if hotels.iter().any(|h| h != first) => country.to_string(),
        (Some(first), _) => (*first).to_string(),
        _ => legs
            .iter()
            .find_map(|l| l.name.clone().or_else(|| l.provider.clone()))
            .unwrap_or_else(|| "Booking".to_string()),
    }
}

/// The country they slept in for some nights that none of `away` is in: a
/// change of planes in Doha does not make Japan a trip to Doha.
fn slept_beyond<'a>(stays: &[&'a &Leg], away: &[&Place]) -> Option<&'a str> {
    let country = stays.first()?.to.as_ref()?.country.as_deref()?;
    let there = iso(country)?;
    let reached = away.iter().any(|p| {
        // A place of no known country may be there: then nothing is claimed.
        p.country
            .as_deref()
            .and_then(iso)
            .is_none_or(|c| c == there)
    });
    let nights: i64 = stays
        .iter()
        .filter_map(|l| Some((wall(&l.ends)?.date() - wall(&l.starts)?.date()).num_days()))
        .sum();
    (!away.is_empty() && !reached && nights >= NIGHTS).then_some(country)
}

/// A country as its ISO code: a ticket gives "FR", a hotel's address "France".
/// `None` for a name not listed.
fn iso(country: &str) -> Option<&str> {
    const NAMES: [(&str, &str); 30] = [
        ("Austria", "AT"),
        ("Belgium", "BE"),
        ("Canada", "CA"),
        ("Croatia", "HR"),
        ("Czech Republic", "CZ"),
        ("Czechia", "CZ"),
        ("Denmark", "DK"),
        ("Estonia", "EE"),
        ("Finland", "FI"),
        ("France", "FR"),
        ("Germany", "DE"),
        ("Greece", "GR"),
        ("Hungary", "HU"),
        ("Iceland", "IS"),
        ("Ireland", "IE"),
        ("Italy", "IT"),
        ("Japan", "JP"),
        ("Latvia", "LV"),
        ("Lithuania", "LT"),
        ("Luxembourg", "LU"),
        ("Netherlands", "NL"),
        ("Norway", "NO"),
        ("Poland", "PL"),
        ("Portugal", "PT"),
        ("Spain", "ES"),
        ("Sweden", "SE"),
        ("Switzerland", "CH"),
        ("Turkey", "TR"),
        ("United Kingdom", "GB"),
        ("United States", "US"),
    ];
    if country.len() == 2 {
        return Some(country);
    }
    let named = NAMES.iter().find(|(n, _)| *n == country);
    named.map(|(_, code)| *code)
}
