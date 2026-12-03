//! Transitous, the open European planner (a MOTIS server): which run a booked
//! train is, and how that run is going.
//!
//! ⚠ **A run is the booked train only when its timetable says so.** The train
//! number must agree and the scheduled departure at the boarding station must
//! equal the booked one, to the minute. A feed that is wrong then yields
//! nothing, not a wrong time.
//!
//! One kind of wrong is known and corrected, in [`MISREAD`]: a feed whose
//! times are written in one zone and read in another. Its listed times are
//! tried as given and then corrected; the booked time still has to match, so
//! a correction that is no longer needed (the feed fixed) is never applied.
//!
//! [`pick`] and [`read`] work on the answers as JSON and are where the rules
//! live; [`Transitous::find`] and [`Transitous::follow`] only fetch.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Duration, Offset, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::Value;

use super::{Call, Status};
use crate::itinerary::{Geo, Leg, Place};

/// Shown as a status's source.
pub const SOURCE: &str = "Transitous";

/// Long-distance and regional rail; the metro and suburban lines at a big
/// station would crowd them out of an answer.
const MODES: &str = "HIGHSPEED_RAIL,LONG_DISTANCE,NIGHT_RAIL,REGIONAL_RAIL";
/// How far from the booked station a stop still counts as it, in metres.
const RADIUS: u32 = 500;
/// Departures are listed by expected time: a late train is found only if the
/// look-ahead covers its delay.
const LOOK_AHEAD: Duration = Duration::hours(6);

/// Feeds whose times Transitous reads in the wrong zone: the feed's id as it
/// appears in a trip id, the zone its times are written in, the zone they are
/// read as. Eurostar's lists London times as Paris times, so every train
/// shows an hour early (9018, booked 11:31 London, listed 10:31Z).
const MISREAD: [(&str, Tz, Tz); 1] = [(
    "fr-eurostar-gtfs-plan-de-transport-et-temps-reel",
    chrono_tz::Europe::London,
    chrono_tz::Europe::Paris,
)];

/// The most any [`MISREAD`] correction moves a time, so a search reaches a
/// misread listing.
const MOST_MISREAD: Duration = Duration::hours(1);

fn offset(tz: Tz, at: DateTime<Utc>) -> Duration {
    Duration::seconds(i64::from(
        tz.offset_from_utc_datetime(&at.naive_utc())
            .fix()
            .local_minus_utc(),
    ))
}

/// What may have to be added to a run's listed times: nothing, then its
/// feed's known misreading.
fn corrections(trip_id: &str, at: DateTime<Utc>) -> Vec<Duration> {
    let mut out = vec![Duration::zero()];
    for (feed, written, read_as) in MISREAD {
        if trip_id.contains(&format!("_{feed}_")) {
            out.push(offset(read_as, at) - offset(written, at));
        }
    }
    out
}

/// The correction that makes a listed time the booked one, if any does.
fn matching(trip_id: &str, listed: DateTime<Utc>, booked: DateTime<Utc>) -> Option<Duration> {
    corrections(trip_id, listed)
        .into_iter()
        .find(|c| listed + *c == booked)
}

/// The run a booked train is, as Transitous names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub trip_id: String,
    /// The boarding stop, as this run's feed names it.
    pub stop_id: String,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn time(v: &Value, key: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text(v, key)?)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// The run in a `stoptimes` answer that is the booked train: same number,
/// same scheduled departure. One train listed by two feeds (DB's and SNCF's)
/// is one run: the copy with real-time data leads, then one with a platform.
pub fn pick(stoptimes: &Value, number: &str, booked: DateTime<Utc>) -> Option<Run> {
    stoptimes
        .get("stopTimes")?
        .as_array()?
        .iter()
        .filter(|s| text(s, "tripShortName") == Some(number))
        .filter(|s| {
            s.get("place")
                .and_then(|p| time(p, "scheduledDeparture"))
                .and_then(|t| matching(text(s, "tripId")?, t, booked))
                .is_some()
        })
        .max_by_key(|s| {
            (
                flag(s, "realTime"),
                s.get("place").and_then(|p| text(p, "track")).is_some(),
            )
        })
        .map(|s| Run {
            trip_id: text(s, "tripId").unwrap_or_default().to_string(),
            stop_id: s
                .get("place")
                .and_then(|p| text(p, "stopId"))
                .unwrap_or_default()
                .to_string(),
        })
        .filter(|r| !r.trip_id.is_empty())
}

/// Metres between two points (haversine; ample for "which stop is this").
pub fn metres(a: Geo, b: Geo) -> f64 {
    let (la1, la2) = (a.lat.to_radians(), b.lat.to_radians());
    let dla = la2 - la1;
    let dlo = (b.lon - a.lon).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6_371_000.0 * h.sqrt().asin()
}

fn geo(stop: &Value) -> Option<Geo> {
    Some(Geo {
        lat: stop.get("lat")?.as_f64()?,
        lon: stop.get("lon")?.as_f64()?,
    })
}

/// Whether a stop's name is the place's: one contains the other, ignoring
/// case and spacing ("Karlsruhe Hbf" and "KARLSRUHE HBF").
fn named(stop: &Value, place: &Place) -> bool {
    let squash = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (a, b) = (
        squash(text(stop, "name").unwrap_or("")),
        squash(&place.name),
    );
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

/// The stop of a run that is `place`: within [`RADIUS`] when both have
/// coordinates (the nearest), else by name.
fn stop_for<'a>(stops: &[&'a Value], place: &Place) -> Option<&'a Value> {
    if let Some(g) = place.geo {
        let near = stops
            .iter()
            .filter_map(|s| Some((*s, metres(g, geo(s)?))))
            .filter(|(_, d)| *d <= f64::from(RADIUS))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(s, _)| s);
        if near.is_some() {
            return near;
        }
    }
    stops.iter().copied().find(|s| named(s, place))
}

/// A stop's times, `fix` added to each (see [`MISREAD`]).
fn call(stop: &Value, departing: bool, fix: Duration) -> Option<Call> {
    let (sched, exp) = if departing {
        ("scheduledDeparture", "departure")
    } else {
        ("scheduledArrival", "arrival")
    };
    Some(Call {
        scheduled: time(stop, sched)? + fix,
        expected: time(stop, exp).map(|t| t + fix),
        track: text(stop, "track").map(str::to_string),
        scheduled_track: text(stop, "scheduledTrack").map(str::to_string),
        cancelled: flag(stop, "cancelled"),
    })
}

/// The status of `leg` from a `trip` answer: the boarding stop (the run's own
/// stop id, else by place) and the stop for `leg.to`. `None` when the run's
/// timetable no longer gives the booked departure, corrected or not.
pub fn read(trip: &Value, run: &Run, leg: &Leg, checked_at: DateTime<Utc>) -> Option<Status> {
    let part = trip.get("legs")?.as_array()?.first()?;
    let mut stops: Vec<&Value> = vec![part.get("from")?];
    if let Some(mid) = part.get("intermediateStops").and_then(Value::as_array) {
        stops.extend(mid);
    }
    stops.push(part.get("to")?);

    let board = stops
        .iter()
        .copied()
        .find(|s| text(s, "stopId") == Some(run.stop_id.as_str()))
        .or_else(|| stop_for(&stops, leg.from.as_ref()?))?;
    let after: Vec<&Value> = stops
        .iter()
        .copied()
        .skip_while(|s| !std::ptr::eq(*s, board))
        .skip(1)
        .collect();
    let alight = leg.to.as_ref().and_then(|p| stop_for(&after, p));

    let fix = matching(
        &run.trip_id,
        time(board, "scheduledDeparture")?,
        leg.starts.instant()?,
    )?;
    let real_time = flag(part, "realTime");
    let mut departure = call(board, true, fix);
    let mut arrival = alight.and_then(|s| call(s, false, fix));
    if !real_time {
        // The timetable predicts nothing: its "expected" is the plan again.
        for c in [&mut departure, &mut arrival].into_iter().flatten() {
            c.expected = None;
        }
    }
    Some(Status {
        source: SOURCE.to_string(),
        checked_at,
        cancelled: flag(part, "cancelled")
            || flag(part, "tripCancelled")
            || departure.as_ref().is_some_and(|c| c.cancelled),
        departure,
        arrival,
        real_time,
    })
}

/// A client for one Transitous server.
pub struct Transitous<'a> {
    pub http: &'a reqwest::Client,
    /// `https://api.transitous.org`, or a stand-in in tests.
    pub base: &'a str,
}

/// Names the software only, as Transitous asks of its clients.
const USER_AGENT: &str = "travel-itinerary/0.1 (self-hosted)";
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

impl Transitous<'_> {
    async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        let url = format!("{}{path}", self.base.trim_end_matches('/'));
        let resp = self
            .http
            .get(&url)
            .query(query)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .timeout(TIMEOUT)
            .send()
            .await
            .with_context(|| format!("Transitous {path}"))?;
        let status = resp.status();
        let body = resp.text().await.context("Transitous body")?;
        if !status.is_success() {
            bail!(
                "Transitous {path}: {status}: {}",
                body.chars().take(200).collect::<String>()
            );
        }
        serde_json::from_str(&body).with_context(|| format!("Transitous {path}: not JSON"))
    }

    /// Where the leg boards: its coordinates, or the station found by name.
    async fn boarding(&self, place: &Place) -> Result<Option<Geo>> {
        if place.geo.is_some() {
            return Ok(place.geo);
        }
        let found = self
            .get(
                "/api/v1/geocode",
                &[("text", place.name.clone()), ("type", "STOP".into())],
            )
            .await?;
        Ok(found.as_array().and_then(|a| a.first()).and_then(geo))
    }

    /// The run that is `leg`, if Transitous has one whose timetable agrees.
    pub async fn find(&self, leg: &Leg) -> Result<Option<Run>> {
        let (Some(number), Some(booked), Some(from)) =
            (leg.train_number(), leg.starts.instant(), leg.from.as_ref())
        else {
            return Ok(None);
        };
        let Some(at) = self.boarding(from).await? else {
            return Ok(None);
        };
        let start = booked - Duration::minutes(10) - MOST_MISREAD;
        let answer = self
            .get(
                "/api/v5/stoptimes",
                &[
                    ("center", format!("{},{}", at.lat, at.lon)),
                    ("radius", RADIUS.to_string()),
                    ("time", start.to_rfc3339_opts(SecondsFormat::Secs, true)),
                    ("window", LOOK_AHEAD.num_seconds().to_string()),
                    ("n", "1".into()),
                    ("mode", MODES.into()),
                ],
            )
            .await?;
        Ok(pick(&answer, number, booked))
    }

    /// How `run` is going, for `leg`.
    pub async fn follow(&self, run: &Run, leg: &Leg) -> Result<Option<Status>> {
        let trip = self
            .get("/api/v5/trip", &[("tripId", run.trip_id.clone())])
            .await?;
        Ok(read(&trip, run, leg, Utc::now()))
    }
}
