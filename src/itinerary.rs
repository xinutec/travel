//! The itinerary, built at read time from what kitinerary found in each stored
//! message (docs/design/overview.md §4).
//!
//! ⚠ **A time is shown as the document wrote it, never given an invented
//! zone.** kitinerary returns three shapes: an object with an offset and an
//! IANA zone, a UTC instant (`…Z`), and a wall time with no zone at all. A wall
//! time stays a wall time; a UTC instant is told by its station's clock where
//! the station's country has one zone.
//!
//! ⚠ **One leg often arrives twice** — Trainline's email carries the same ICE
//! as a calendar entry (UTC, no seat) and as a PDF ticket (wall time, seat).
//! [`merge`] folds legs with the same kind and reference whose dates agree and
//! whose train or flight numbers do not contradict. Two legs of ONE booking on
//! ONE day where one lacks a number would also fold; that is the known limit.

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use crate::token::Token;

/// What sort of reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Kind {
    Train,
    Bus,
    Flight,
    Lodging,
    Event,
    /// A ticket that is not a reservation: a day pass, a city single.
    Ticket,
    Other,
}

/// A moment as the document gave it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct When {
    /// Wall time where it happens, `YYYY-MM-DDTHH:MM` (or a date alone).
    pub local: Option<String>,
    /// The IANA zone of `local`, when the document named one.
    pub zone: Option<String>,
    /// The instant, when the document fixed one.
    #[ts(type = "string | null")]
    pub utc: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Place {
    pub name: String,
    /// The town it is in, for a station or an airport: "Paris".
    pub town: Option<String>,
    pub country: Option<String>,
    /// Where it is, so the phone can tell you are there.
    pub geo: Option<Geo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Geo {
    pub lat: f64,
    pub lon: f64,
}

/// One leg, stay or event.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Leg {
    pub kind: Kind,
    /// The booking reference.
    pub reference: Option<String>,
    /// Who runs it: "DB AG", an airline, the hotel.
    pub provider: Option<String>,
    /// Train or flight number ("ICE 123", "LH 123"), or the stay's or event's name.
    pub name: Option<String>,
    pub from: Option<Place>,
    pub to: Option<Place>,
    pub starts: When,
    pub ends: When,
    /// "Coach 12, seat 248".
    pub seat: Option<String>,
    /// The fare or ticket name ("Super Sparpreis Europa").
    pub ticket: Option<String>,
    /// The ticket's barcodes, to show at the gate.
    pub tickets: Vec<Token>,
    /// A copy of it said it was cancelled.
    pub cancelled: bool,
    /// When the operator asked you to be at the station for it, from its own
    /// message about this trip (Eurostar's "Essential info").
    pub arrive_by: When,
    /// When to be at the station, by the booked time (`be_there.rs`); filled
    /// once the copies are merged, as the advice may come from another message.
    pub be_there: Option<crate::be_there::BeThere>,
    /// When to set off for its station: from where the owner is, near the time,
    /// or before a change across town, from where the train before comes in
    /// (`leave.rs`).
    pub leave: Option<crate::leave::Leave>,
    /// The owner is at its boarding station, by their phone's last position
    /// (`leave::here`), and until when that answer stands: a copy kept
    /// offline ages out by it. Decided on the server; the device's own
    /// location only stands in while offline.
    #[ts(type = "string | null")]
    pub here_until: Option<DateTime<Utc>>,
    /// The walk to it from the station the train before arrives at, when
    /// that is another station near by (`walks.rs`).
    pub walk: Option<crate::walks::Walk>,
    /// How the change to it from the ride before stands (`change.rs`); none
    /// when it is no change, or the way between the stations is not known.
    pub change: Option<crate::change::Change>,
    /// The way home after it, when it ends a journey and home is set
    /// (`homeward.rs`).
    pub home_way: Option<crate::leave::Leave>,
    /// The stored messages it was read from.
    #[ts(type = "Array<number>")]
    pub messages: Vec<crate::ids::SourceMessageId>,
    /// How it is running, when it has been looked up (`status.rs`).
    pub status: Option<crate::status::Status>,
    /// The time away it is part of (`away.rs`); none without a date.
    pub trip: Option<crate::away::TripRef>,
    /// When the message it was read from arrived.
    #[serde(skip)]
    #[ts(skip)]
    pub issued: Option<DateTime<Utc>>,
    /// Read from a message that states the whole booking as it now stands
    /// (`eurostar::STATEMENT`), so it outranks what older messages said.
    #[serde(skip)]
    #[ts(skip)]
    pub statement: bool,
    /// Only advice about a leg read elsewhere (`eurostar::ADVICE`): it adds to
    /// that leg, and is dropped if there is none.
    #[serde(skip)]
    #[ts(skip)]
    pub advice: bool,
    /// What an operator's email said about how it runs (`eurostar::STATUS`);
    /// [`merge`] turns the newest into the leg's status.
    #[serde(skip)]
    #[ts(skip)]
    pub reported: Option<Reported>,
}

/// An operator's word on how a leg runs, as its email gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reported {
    pub source: String,
    pub departs: Option<DateTime<Utc>>,
    pub arrives: Option<DateTime<Utc>>,
    /// New times as bare wall times, from a note that names no booking
    /// (Trainline's): placed in the zones of the train it attaches to.
    pub departs_wall: Option<chrono::NaiveTime>,
    pub arrives_wall: Option<chrono::NaiveTime>,
    /// When the email arrived.
    pub at: Option<DateTime<Utc>>,
}

fn reported(v: Option<&Value>) -> Option<Reported> {
    let v = v?;
    Some(Reported {
        source: text(v, "source")?,
        departs: when(v.get("departs")).instant(),
        arrives: when(v.get("arrives")).instant(),
        departs_wall: text(v, "departs_wall")
            .and_then(|t| chrono::NaiveTime::parse_from_str(&t, "%H:%M").ok()),
        arrives_wall: text(v, "arrives_wall")
            .and_then(|t| chrono::NaiveTime::parse_from_str(&t, "%H:%M").ok()),
        at: None,
    })
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn number(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// kitinerary's time value, in any of its three shapes.
pub fn when(v: Option<&Value>) -> When {
    let Some(v) = v else {
        return When::default();
    };
    let (raw, zone) = match v {
        Value::String(s) => (s.trim().to_string(), None),
        Value::Object(_) => match text(v, "@value") {
            Some(s) => (s, text(v, "timezone")),
            None => return When::default(),
        },
        _ => return When::default(),
    };
    if let Ok(dt) = DateTime::parse_from_rfc3339(&raw) {
        let utc = dt.with_timezone(&Utc);
        // An offset of its own is the wall time; a bare `Z` says nothing about
        // where the train is.
        let local = if raw.ends_with('Z') && zone.is_none() {
            None
        } else {
            Some(dt.naive_local().format("%Y-%m-%dT%H:%M").to_string())
        };
        return When {
            local,
            zone,
            utc: Some(utc),
        };
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(&raw, "%Y-%m-%dT%H:%M:%S") {
        return When {
            local: Some(dt.format("%Y-%m-%dT%H:%M").to_string()),
            zone,
            utc: None,
        };
    }
    if let Ok(d) = NaiveDate::parse_from_str(&raw, "%Y-%m-%d") {
        return When {
            local: Some(d.format("%Y-%m-%d").to_string()),
            zone,
            utc: None,
        };
    }
    When::default()
}

impl When {
    /// The instant: given, or the wall time in its named zone. A wall time
    /// with no zone is no instant.
    pub fn instant(&self) -> Option<DateTime<Utc>> {
        if let Some(u) = self.utc {
            return Some(u);
        }
        let local = NaiveDateTime::parse_from_str(self.local.as_deref()?, "%Y-%m-%dT%H:%M").ok()?;
        let zone: chrono_tz::Tz = self.zone.as_deref()?.parse().ok()?;
        local
            .and_local_timezone(zone)
            .single()
            .map(|t| t.with_timezone(&Utc))
    }

    /// An instant alone, told by the clock at `place`: its country's zone,
    /// when it has one.
    fn told_at(&mut self, place: Option<&Place>) {
        let country = place.and_then(|p| p.country.as_deref());
        if let (Some(utc), None, None) = (self.utc, &self.zone, timed(self))
            && let Some(tz) = country.and_then(crate::stations::zone)
        {
            self.local = Some(utc.with_timezone(&tz).format("%Y-%m-%dT%H:%M").to_string());
            self.zone = Some(tz.name().to_string());
        }
    }

    /// This, or the day alone when this has no time at all: a ticket that
    /// names its day but not its train still belongs on that day.
    fn or_day(self, day: Option<&Value>) -> When {
        if self.local.is_some() || self.utc.is_some() {
            return self;
        }
        match day.and_then(Value::as_str).map(str::trim) {
            Some(d) if NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok() => When {
                local: Some(d.to_string()),
                zone: None,
                utc: None,
            },
            _ => self,
        }
    }
}

fn place(v: Option<&Value>) -> Option<Place> {
    let v = v?;
    if let Some(a) = text(v, "iataCode").and_then(|c| crate::airports::by_code(&c)) {
        return Some(Place {
            // Named after its town alone, it says that it is the airport.
            name: if a.name == a.town {
                format!("{} Airport", a.name)
            } else {
                a.name.to_string()
            },
            town: Some(a.town.to_string()),
            country: Some(a.country.to_string()),
            geo: Some(a.geo),
        });
    }
    let mut name = text(v, "name").or_else(|| text(v, "iataCode"))?;
    // kitinerary keeps a station code as the name it could not resolve
    // ("FRPNO"); a known code reads as the station instead.
    if let Some(known) = text(v, "identifier").and_then(|id| crate::stations::name(&id))
        && text(v, "identifier").is_some_and(|id| id.ends_with(&format!(":{name}")))
    {
        name = known.to_string();
    }
    // SNCF's tickets write station names in capitals ("KARLSRUHE HBF"): read
    // them in normal case, so one station reads one way. A code is not a name.
    let is_code = name.len() <= 3
        || text(v, "identifier").is_some_and(|id| id.ends_with(&format!(":{name}")));
    if !is_code && name.chars().any(char::is_alphabetic) && !name.chars().any(char::is_lowercase) {
        name = normal_case(&name);
    }
    let country = v.get("address").and_then(|a| text(a, "addressCountry"));
    let given = v.get("geo").and_then(|g| {
        Some(Geo {
            lat: g.get("latitude")?.as_f64()?,
            lon: g.get("longitude")?.as_f64()?,
        })
    });
    let geo = given.or_else(|| {
        let (lat, lon) = crate::stations::geo(&text(v, "identifier")?)?;
        Some(Geo { lat, lon })
    });
    let station = text(v, "@type").is_some_and(|t| t == "TrainStation" || t == "BusStation");
    Some(Place {
        town: station.then(|| crate::towns::of_station(&name)),
        name,
        country,
        geo,
    })
}

/// Words a station's name keeps small, except at its start.
const SMALL: [&str; 10] = ["de", "du", "des", "la", "le", "les", "l", "d", "sur", "en"];

/// "GARE DE L'EST" → "Gare de l'Est": each word capitalised, small words kept
/// small, and a capital again after a hyphen or an apostrophe.
pub fn normal_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut word = String::new();
    let mut first = true;
    let flush = |word: &mut String, out: &mut String, first: &mut bool| {
        if word.is_empty() {
            return;
        }
        let lower = word.to_lowercase();
        if !*first && SMALL.contains(&lower.as_str()) {
            out.push_str(&lower);
        } else {
            let mut cs = lower.chars();
            if let Some(c) = cs.next() {
                out.extend(c.to_uppercase());
                out.push_str(cs.as_str());
            }
        }
        *first = false;
        word.clear();
    };
    for c in name.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut out, &mut first);
            out.push(c);
        }
    }
    flush(&mut word, &mut out, &mut first);
    out
}

fn seat(ticket: Option<&Value>) -> Option<String> {
    let s = ticket?.get("ticketedSeat")?;
    let section = text(s, "seatSection");
    let number = text(s, "seatNumber");
    match (section, number) {
        (Some(c), Some(n)) => Some(format!("Coach {c}, seat {n}")),
        (None, Some(n)) => Some(format!("Seat {n}")),
        (Some(c), None) => Some(format!("Coach {c}")),
        (None, None) => None,
    }
}

/// The barcode a ticket carries, as a list so copies of a leg can pool theirs.
fn tokens(ticket: Option<&Value>) -> Vec<Token> {
    ticket
        .and_then(|t| text(t, "ticketToken"))
        .and_then(|t| crate::token::parse(&t))
        .into_iter()
        .collect()
}

/// One JSON-LD reservation as a leg; `None` for what is not a reservation.
pub fn leg(r: &Value, message: crate::ids::SourceMessageId) -> Option<Leg> {
    let ty = r.get("@type")?.as_str()?;
    let f = r.get("reservationFor").unwrap_or(&Value::Null);
    let ticket = r.get("reservedTicket");
    let mut leg = Leg {
        kind: Kind::Other,
        reference: text(r, "reservationNumber"),
        provider: f
            .get("provider")
            .or_else(|| f.get("airline"))
            .and_then(|p| text(p, "name")),
        name: None,
        from: None,
        to: None,
        starts: When::default(),
        ends: When::default(),
        seat: seat(ticket),
        ticket: ticket.and_then(|t| text(t, "name")),
        tickets: tokens(ticket),
        cancelled: text(r, "reservationStatus")
            .is_some_and(|s| s.ends_with("ReservationCancelled")),
        messages: vec![message],
        status: None,
        trip: None,
        issued: None,
        statement: r
            .get(crate::eurostar::STATEMENT)
            .and_then(Value::as_bool)
            .unwrap_or(false),
        arrive_by: when(r.get(crate::eurostar::ARRIVE_BY)),
        be_there: None,
        leave: None,
        here_until: None,
        walk: None,
        change: None,
        home_way: None,
        advice: r
            .get(crate::eurostar::ADVICE)
            .and_then(Value::as_bool)
            .unwrap_or(false),
        reported: reported(r.get(crate::eurostar::STATUS)),
    };
    match ty {
        "TrainReservation" | "BusReservation" => {
            leg.kind = if ty == "TrainReservation" {
                Kind::Train
            } else {
                Kind::Bus
            };
            leg.name = text(f, "trainNumber")
                .or_else(|| text(f, "busNumber"))
                .or_else(|| text(f, "trainName"))
                .or_else(|| text(f, "busName"));
            leg.from = place(
                f.get("departureStation")
                    .or_else(|| f.get("departureBusStop")),
            );
            leg.to = place(f.get("arrivalStation").or_else(|| f.get("arrivalBusStop")));
            leg.starts = when(f.get("departureTime")).or_day(f.get("departureDay"));
            leg.ends = when(f.get("arrivalTime"));
        }
        "FlightReservation" => {
            leg.kind = Kind::Flight;
            let airline = f.get("airline").and_then(|a| text(a, "iataCode"));
            leg.name = match (airline, number(f, "flightNumber")) {
                (Some(a), Some(n)) => Some(format!("{a} {n}")),
                (None, Some(n)) => Some(n),
                _ => None,
            };
            leg.from = place(f.get("departureAirport"));
            leg.to = place(f.get("arrivalAirport"));
            leg.starts = when(f.get("departureTime")).or_day(f.get("departureDay"));
            leg.ends = when(f.get("arrivalTime"));
        }
        "LodgingReservation" => {
            leg.kind = Kind::Lodging;
            leg.name = text(f, "name");
            leg.to = place(Some(f));
            leg.starts = when(r.get("checkinTime"));
            leg.ends = when(r.get("checkoutTime"));
        }
        "EventReservation" | "FoodEstablishmentReservation" => {
            leg.kind = Kind::Event;
            leg.name = text(f, "name");
            leg.to = place(f.get("location")).or_else(|| place(Some(f)));
            leg.starts = when(f.get("startDate").or_else(|| r.get("startTime")));
            leg.ends = when(f.get("endDate").or_else(|| r.get("endTime")));
        }
        "Ticket" => {
            // A ticket is the whole record here: no reservation wraps it, and
            // its number is not a booking reference, so it never merges.
            leg.kind = Kind::Ticket;
            leg.reference = None;
            leg.name = text(r, "name");
            leg.seat = seat(Some(r));
            leg.ticket = None;
            leg.tickets = tokens(Some(r));
            leg.starts = when(r.get("validFrom"));
            leg.ends = when(r.get("validUntil"));
        }
        t if t.ends_with("Reservation") => {
            leg.name = text(f, "name");
            leg.starts = when(r.get("startTime").or_else(|| f.get("startDate")));
            leg.ends = when(r.get("endTime").or_else(|| f.get("endDate")));
        }
        _ => return None,
    }
    Some(leg)
}

/// Every leg in one message's extraction. A stored result is checked to be a
/// JSON array when it is written (`extract.rs`), so one that no longer reads is
/// an error to report, not an empty trip.
pub fn legs(
    extracted: &str,
    message: crate::ids::SourceMessageId,
) -> Result<Vec<Leg>, serde_json::Error> {
    Ok(serde_json::from_str::<Vec<Value>>(extracted)?
        .iter()
        .filter_map(|r| leg(r, message))
        .collect())
}

/// [`legs`], knowing when the message arrived, which [`merge`] needs to let a
/// newer statement of a booking replace an older one.
pub fn legs_issued(
    extracted: &str,
    message: crate::ids::SourceMessageId,
    issued: DateTime<Utc>,
) -> Result<Vec<Leg>, serde_json::Error> {
    let mut found = legs(extracted, message)?;
    for l in &mut found {
        l.issued = Some(issued);
        if let Some(r) = &mut l.reported {
            r.at = Some(issued);
        }
    }
    Ok(found)
}

/// Drops what a newer statement of the same booking replaced: Eurostar's
/// exchange confirmation restates the booking, so the trip it was exchanged
/// from is no trip at all.
fn supersede(all: Vec<Leg>) -> Vec<Leg> {
    let mut newest: std::collections::HashMap<(Kind, String), DateTime<Utc>> =
        std::collections::HashMap::new();
    for l in &all {
        if let (true, Some(r), Some(t)) = (l.statement, &l.reference, l.issued) {
            let e = newest.entry((l.kind, r.clone())).or_insert(t);
            *e = (*e).max(t);
        }
    }
    all.into_iter()
        .filter(|l| match (&l.reference, l.issued) {
            (Some(r), Some(t)) => newest.get(&(l.kind, r.clone())).is_none_or(|n| t >= *n),
            _ => true,
        })
        .collect()
}

/// The day it starts, by whichever clock the document gave.
fn day(w: &When) -> Option<String> {
    w.local
        .as_deref()
        .map(|l| l[..10.min(l.len())].to_string())
        .or_else(|| w.utc.map(|u| u.format("%Y-%m-%d").to_string()))
}

fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn agree<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// Whether two legs are one leg read twice.
fn same(a: &Leg, b: &Leg) -> bool {
    a.kind == b.kind
        && a.reference.is_some()
        && a.reference == b.reference
        && day(&a.starts).is_some()
        && day(&a.starts) == day(&b.starts)
        && agree(&train_id(a), &train_id(b))
        && agree(&a.starts.utc, &b.starts.utc)
        && agree(&timed(&a.starts), &timed(&b.starts))
        && places_agree(a.from.as_ref(), b.from.as_ref())
}

/// What tells two copies' trains apart: the number when the name ends in one
/// ("TGV INOUI 8534" and a reminder's "8534" are one train), else the name.
fn train_id(l: &Leg) -> Option<String> {
    let name = l.name.as_deref()?.trim_end();
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &name[stem.len()..];
    Some(if digits.is_empty() {
        compact(name)
    } else {
        digits.to_string()
    })
}

/// Whether two names can be one station. Sources write them differently —
/// "St Pancras", "London St Pancras Int'l"; "Gare du Nord", "Paris Gare du
/// Nord" — so one containing the other, or both starting with the same word,
/// is agreement. A day trip's two legs share a booking and a day, and only the
/// station they leave from tells them apart.
fn places_agree(a: Option<&Place>, b: Option<&Place>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return true;
    };
    let (x, y) = (compact(&a.name), compact(&b.name));
    let first = |s: &str| {
        s.split_whitespace()
            .next()
            .map(str::to_lowercase)
            .unwrap_or_default()
    };
    x.contains(&y) || y.contains(&x) || first(&a.name) == first(&b.name)
}

/// The wall time when it has a clock part: a day alone agrees with any time on
/// that day, which [`same`] has already required.
fn timed(w: &When) -> Option<&str> {
    w.local.as_deref().filter(|l| l.contains('T'))
}

fn fill<T: Clone>(into: &mut Option<T>, from: &Option<T>) {
    if into.is_none() {
        into.clone_from(from);
    }
}

fn fill_when(into: &mut When, from: &When) {
    // A zone belongs with the wall time it came with; a time beats a day alone.
    if into.local.is_none() || (timed(into).is_none() && timed(from).is_some()) {
        into.local.clone_from(&from.local);
        into.zone.clone_from(&from.zone);
    }
    fill(&mut into.utc, &from.utc);
}

fn absorb(into: &mut Leg, from: &Leg) {
    fill(&mut into.provider, &from.provider);
    fill(&mut into.name, &from.name);
    fill(&mut into.from, &from.from);
    fill(&mut into.to, &from.to);
    fill_when(&mut into.starts, &from.starts);
    fill_when(&mut into.ends, &from.ends);
    fill(&mut into.seat, &from.seat);
    fill(&mut into.ticket, &from.ticket);
    fill_when(&mut into.arrive_by, &from.arrive_by);
    // The codes of one copy, the newest that has any: a ticket issued again
    // (a second pass for the same seat) replaces the first, it does not join it.
    if into.tickets.is_empty() {
        into.tickets.clone_from(&from.tickets);
    }
    if from
        .reported
        .as_ref()
        .is_some_and(|f| into.reported.as_ref().is_none_or(|i| f.at > i.at))
    {
        into.reported.clone_from(&from.reported);
    }
    into.cancelled |= from.cancelled;
    into.advice &= from.advice;
    for m in &from.messages {
        if !into.messages.contains(m) {
            into.messages.push(*m);
        }
    }
}

/// How full a leg is, so the fuller of two copies leads the merge.
fn richness(l: &Leg) -> usize {
    [
        l.name.is_some(),
        l.seat.is_some(),
        l.provider.is_some(),
        l.starts.zone.is_some(),
        l.starts.local.is_some(),
        l.from.as_ref().is_some_and(|p| p.country.is_some()),
    ]
    .iter()
    .filter(|b| **b)
    .count()
}

/// Folds copies of one leg together, then orders by when it starts.
pub fn merge(all: Vec<Leg>) -> Vec<Leg> {
    let mut all = supersede(all);
    // Newest first, then fullest first: the sort is stable, so of two equally
    // full copies the newer leads, and its advice is the one kept.
    all.sort_by_key(|l| std::cmp::Reverse(l.issued));
    all.sort_by_key(|l| std::cmp::Reverse(richness(l)));
    let mut out: Vec<Leg> = Vec::new();
    for leg in all {
        match out.iter_mut().find(|o| same(o, &leg)) {
            Some(o) => absorb(o, &leg),
            None => out.push(leg),
        }
    }
    let notes: Vec<Leg> = out
        .iter()
        .filter(|l| l.advice && l.reference.is_none())
        .cloned()
        .collect();
    for note in &notes {
        attach_note(&mut out, note);
    }
    out.retain(|l| !l.advice);
    for l in &mut out {
        l.starts.told_at(l.from.as_ref());
        l.ends.told_at(l.to.as_ref());
        l.status = l.reported.as_ref().and_then(|r| reported_status(l, r));
        l.name_by_operator();
    }
    out.sort_by_key(sort_key);
    out
}

/// A delay note that names no booking (Trainline's) goes to the train booked
/// at its booked wall time, on its day, between its stations; none fitting,
/// or two, and it goes nowhere. Its new wall times are placed in that train's
/// zones.
fn attach_note(out: &mut [Leg], note: &Leg) {
    let (Some(r), Some(booked)) = (&note.reported, timed(&note.starts)) else {
        return;
    };
    let fits: Vec<usize> = out
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            !l.advice
                && l.kind == Kind::Train
                && timed(&l.starts) == Some(booked)
                && note.from.is_some()
                && note.to.is_some()
                && l.from.is_some()
                && l.to.is_some()
                && places_agree(l.from.as_ref(), note.from.as_ref())
                && places_agree(l.to.as_ref(), note.to.as_ref())
        })
        .map(|(i, _)| i)
        .collect();
    let [i] = fits[..] else { return };
    let leg = &out[i];
    let word = Reported {
        departs: r.departs_wall.and_then(|t| placed(&leg.starts, t)),
        arrives: r.arrives_wall.and_then(|t| placed(&leg.ends, t)),
        departs_wall: None,
        arrives_wall: None,
        ..r.clone()
    };
    if out[i].reported.as_ref().is_none_or(|x| word.at > x.at) {
        out[i].reported = Some(word);
    }
}

/// A new wall time for a booked moment, in its zone: on its day, or the next
/// when that is the nearer (a late train past midnight).
fn placed(booked: &When, t: chrono::NaiveTime) -> Option<DateTime<Utc>> {
    let at = booked.instant()?;
    let zone: chrono_tz::Tz = booked.zone.as_deref()?.parse().ok()?;
    let day = NaiveDate::parse_from_str(booked.local.as_deref()?.get(..10)?, "%Y-%m-%d").ok()?;
    [Some(day), day.succ_opt()]
        .into_iter()
        .flatten()
        .filter_map(|d| d.and_time(t).and_local_timezone(zone).single())
        .map(|d| d.with_timezone(&Utc))
        .min_by_key(|d| (*d - at).num_minutes().abs())
}

/// An email's word as a status: its times against the booked ones. Without a
/// booked instant there is nothing to be late against, and no status.
fn reported_status(leg: &Leg, r: &Reported) -> Option<crate::status::Status> {
    let call = |booked: Option<DateTime<Utc>>, expected: Option<DateTime<Utc>>| {
        Some(crate::status::Call {
            scheduled: booked?,
            expected: Some(expected?),
            track: None,
            scheduled_track: None,
            cancelled: false,
        })
    };
    let departure = call(leg.starts.instant(), r.departs);
    let arrival = call(leg.ends.instant(), r.arrives);
    if departure.is_none() && arrival.is_none() {
        return None;
    }
    Some(crate::status::Status {
        source: r.source.clone(),
        checked_at: r.at?,
        departure,
        arrival,
        cancelled: false,
        real_time: true,
    })
}

/// UTC when known, else the wall time read as if it were UTC: hours off at
/// worst, which is ordering, not display.
fn sort_key(l: &Leg) -> String {
    match (&l.starts.utc, &l.starts.local) {
        (Some(u), _) => u.format("%Y-%m-%dT%H:%M").to_string(),
        (None, Some(local)) => local.clone(),
        (None, None) => String::from("9999"),
    }
}

impl Leg {
    /// Going somewhere, rather than being there.
    pub fn is_ride(&self) -> bool {
        matches!(self.kind, Kind::Train | Kind::Bus | Kind::Flight)
    }

    /// Cancelled by the booking, or by the operator's live word.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled || self.status.as_ref().is_some_and(|s| s.cancelled)
    }

    /// A train named by its number alone ("9047", as Eurostar's passes give
    /// it) is called by its operator and number ("Eurostar 9047"), as a
    /// ticket that names its kind is ("ICE 9590"). The number is unchanged.
    fn name_by_operator(&mut self) {
        let bare = self
            .name
            .as_deref()
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if let (true, Kind::Train, Some(op)) = (bare, self.kind, self.provider.as_deref()) {
            self.name = Some(format!("{op} {}", self.name.as_deref().unwrap_or_default()));
        }
    }

    /// The train's number, the digits that end its name ("TGV INOUI 9999" →
    /// "9999"); `None` for a leg that is not a train or names none.
    pub fn train_number(&self) -> Option<&str> {
        if self.kind != Kind::Train {
            return None;
        }
        let name = self.name.as_deref()?.trim_end();
        let digits = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let number = &name[digits.len()..];
        (!number.is_empty()).then_some(number)
    }

    /// What names this leg across re-reads of the mail: kind, booking, day and
    /// train (its number, or its departure time where the booking names none,
    /// as Eurostar's do). Message ids change when mail is re-read; this does not.
    pub fn key(&self) -> Option<String> {
        if self.kind != Kind::Train {
            return None;
        }
        let train = match self.train_number() {
            Some(n) => n.to_string(),
            None => format!("at {}", timed(&self.starts)?.get(11..16)?),
        };
        Some(format!(
            "{:?}|{}|{}|{train}",
            self.kind,
            self.reference.as_deref()?,
            day(&self.starts)?,
        ))
    }
}
