//! Transport for London's open API (api.tfl.gov.uk, no key needed): the
//! journey planner, live departures at a station, and line status. The
//! commute (`commute/`) reads all three. Parsing is apart from the
//! calls, so it is tested on recorded answers.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Europe::London;
use serde_json::Value;

use crate::itinerary::Geo;

const USER_AGENT: &str = "travel-itinerary/0.1 (self-hosted)";
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// The modes a London commute is planned over: rail that TfL tracks live,
/// and the walks between.
const MODES: &str = "tube,overground,elizabeth-line,dlr,walking";

pub struct Tfl<'a> {
    pub http: &'a reqwest::Client,
    pub base: &'a str,
}

/// The first ride of a route: where it is boarded, on which line, which way.
#[derive(Debug, Clone, PartialEq)]
pub struct Boarding {
    /// TfL's line id: "metropolitan".
    pub line: String,
    /// As people say it: "Metropolitan".
    pub line_name: String,
    /// "inbound" or "outbound", as live departures say it.
    pub direction: String,
    /// The station's NaPTAN id: "940GZZLUFYR".
    pub stop: String,
    /// Where the ride is left: a train must go at least this far.
    pub alights: String,
    pub stop_name: String,
    /// Where the station is, to tell when the owner is there.
    pub at: Option<Geo>,
    /// When the timetable has it leave.
    pub departs: DateTime<Utc>,
}

/// One way the planner offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub first: Boarding,
    pub arrives: DateTime<Utc>,
    /// Rides after the first.
    pub changes: usize,
    /// The planner's own walk before the first ride, in minutes.
    pub walk_before: i64,
    /// Its lines (TfL ids) in trouble where it rides them, not elsewhere.
    pub disrupted: Vec<String>,
}

/// A train due at a station.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrival {
    pub line: String,
    pub direction: String,
    pub towards: String,
    /// The NaPTAN id of where the train ends, when the board knows.
    pub destination: Option<String>,
    pub expected: DateTime<Utc>,
}

/// The order a line calls at its stations, one way, branch by branch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StopOrder(pub Vec<Vec<String>>);

impl StopOrder {
    /// Whether a train from `from` ending at `end` calls at `to`: on some
    /// branch, `from` comes before `to` and `end` is not before `to`. `None`
    /// when no branch has all three.
    pub fn reaches(&self, from: &str, to: &str, end: &str) -> Option<bool> {
        let at = |b: &[String], s: &str| b.iter().position(|x| x == s);
        let mut known = false;
        for branch in &self.0 {
            let (Some(f), Some(t), Some(e)) = (at(branch, from), at(branch, to), at(branch, end))
            else {
                continue;
            };
            if f < t && t <= e {
                return Some(true);
            }
            known = true;
        }
        known.then_some(false)
    }
}

/// A line's stop order, from its route sequence.
pub fn stop_order(answer: &Value) -> StopOrder {
    StopOrder(
        answer
            .get("orderedLineRoutes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let ids = r.get("naptanIds")?.as_array()?;
                Some(
                    ids.iter()
                        .filter_map(|i| Some(i.as_str()?.to_string()))
                        .collect(),
                )
            })
            .collect(),
    )
}

/// A line not running as it should.
#[derive(Debug, Clone, PartialEq)]
pub struct LineStatus {
    /// TfL's line id: "metropolitan".
    pub id: String,
    /// "Metropolitan".
    pub line: String,
    /// TfL's code for how it runs (`/Line/Meta/Severity`).
    pub severity: i64,
    /// TfL's words for it: "Minor Delays", "Part Suspended".
    pub status: String,
    /// TfL's explanation, when it gives one.
    pub reason: Option<String>,
}

impl LineStatus {
    /// Enough to change plans: special service, closed, suspended, severely
    /// delayed, reduced, by bus, or not running.
    pub fn serious(&self) -> bool {
        matches!(self.severity, 0..=8 | 11 | 16 | 20)
    }
}

/// `path` with each `lat,lon` part as `…`: a journey's ends are the owner's
/// places, and an error is logged.
pub fn unpointed(path: &str) -> String {
    path.split('/')
        .map(|part| {
            let point = part
                .split_once(',')
                .is_some_and(|(a, b)| a.parse::<f64>().is_ok() && b.parse::<f64>().is_ok());
            if point { "…" } else { part }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// TfL's planner times are London wall times without an offset.
fn london(s: &str) -> Option<DateTime<Utc>> {
    let wall = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok()?;
    London
        .from_local_datetime(&wall)
        .earliest()
        .map(|t| t.with_timezone(&Utc))
}

fn text<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(v, |v, k| v.get(*k))?.as_str()
}

/// The planner's journeys, each by its first ride. A journey with no ride
/// (walking all the way) is not a route to catch.
pub fn routes(answer: &Value) -> Vec<Route> {
    let journeys = answer.get("journeys").and_then(Value::as_array);
    journeys
        .into_iter()
        .flatten()
        .filter_map(|j| {
            let legs = j.get("legs")?.as_array()?;
            let rides: Vec<&Value> = legs
                .iter()
                .filter(|l| text(l, &["mode", "id"]) != Some("walking"))
                .collect();
            let first = rides.first()?;
            let walk_before = legs
                .iter()
                .take_while(|l| text(l, &["mode", "id"]) == Some("walking"))
                .filter_map(|l| l.get("duration").and_then(Value::as_i64))
                .sum();
            let option = first.get("routeOptions")?.as_array()?.first()?;
            Some(Route {
                first: Boarding {
                    line: text(option, &["lineIdentifier", "id"])?.to_string(),
                    line_name: text(option, &["lineIdentifier", "name"])?.to_string(),
                    direction: text(option, &["direction"])?.to_lowercase(),
                    stop: text(first, &["departurePoint", "naptanId"])?.to_string(),
                    alights: text(first, &["arrivalPoint", "naptanId"])?.to_string(),
                    stop_name: text(first, &["departurePoint", "commonName"])?
                        .trim_end_matches(" Underground Station")
                        .to_string(),
                    at: first.get("departurePoint").and_then(|p| {
                        Some(Geo {
                            lat: p.get("lat")?.as_f64()?,
                            lon: p.get("lon")?.as_f64()?,
                        })
                    }),
                    departs: london(text(first, &["departureTime"])?)?,
                },
                arrives: london(text(j, &["arrivalDateTime"])?)?,
                changes: rides.len() - 1,
                walk_before,
                disrupted: rides
                    .iter()
                    .filter(|l| l.get("isDisrupted") == Some(&Value::Bool(true)))
                    .filter_map(|l| {
                        let option = l.get("routeOptions")?.as_array()?.first()?;
                        Some(text(option, &["lineIdentifier", "id"])?.to_string())
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The bound a platform serves: "Southbound" in "Southbound - Platform 5".
fn bound(a: &Value) -> Option<&str> {
    text(a, &["platformName"])?.split(" - ").next()
}

/// What TfL says when the board does not know where a train goes.
const UNKNOWN_TOWARDS: &str = "Check Front of Train";

/// Live departures at a station, soonest first. A train the board gives no
/// direction takes the direction of the others leaving from its side
/// ("Southbound"): on the same line, else on any.
pub fn arrivals(answer: &Value) -> Vec<Arrival> {
    let all: Vec<&Value> = answer.as_array().into_iter().flatten().collect();
    let known: Vec<(&str, &str, String)> = all
        .iter()
        .filter_map(|a| {
            Some((
                text(a, &["lineId"])?,
                bound(a)?,
                text(a, &["direction"])?.to_lowercase(),
            ))
        })
        .collect();
    let side = |line: &str, side: &str| {
        let on = |same_line: bool| {
            known
                .iter()
                .find(|(l, b, _)| *b == side && (!same_line || *l == line))
                .map(|(_, _, d)| d.clone())
        };
        on(true).or_else(|| on(false))
    };
    let mut out: Vec<Arrival> = all
        .iter()
        .filter_map(|a| {
            let line = text(a, &["lineId"])?;
            let direction = match text(a, &["direction"]) {
                Some(d) => d.to_lowercase(),
                None => side(line, bound(a)?)?,
            };
            let towards = text(a, &["towards"]).unwrap_or_default();
            Some(Arrival {
                line: line.to_string(),
                direction,
                towards: if towards == UNKNOWN_TOWARDS {
                    ""
                } else {
                    towards
                }
                .to_string(),
                destination: text(a, &["destinationNaptanId"]).map(str::to_string),
                expected: DateTime::parse_from_rfc3339(text(a, &["expectedArrival"])?)
                    .ok()?
                    .with_timezone(&Utc),
            })
        })
        .collect();
    out.sort_by_key(|a| a.expected);
    out
}

/// TfL's codes for a line that runs: "Good Service", and those about access or
/// news ("No Step Free Access", "No Issues", "Information").
const RUNS: [i64; 4] = [10, 13, 18, 19];

/// The lines in `answer` not running as they should.
pub fn troubles(answer: &Value) -> Vec<LineStatus> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|line| {
            let id = text(line, &["id"]).unwrap_or_default().to_string();
            let name = text(line, &["name"]).unwrap_or_default().to_string();
            line.get("lineStatuses")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(move |s| {
                    let severity = s.get("statusSeverity")?.as_i64()?;
                    (!RUNS.contains(&severity)).then(|| LineStatus {
                        id: id.clone(),
                        line: name.clone(),
                        severity,
                        status: text(s, &["statusSeverityDescription"])
                            .unwrap_or_default()
                            .to_string(),
                        reason: text(s, &["reason"]).map(|r| r.trim().to_string()),
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

impl Tfl<'_> {
    async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        let url = format!("{}{path}", self.base.trim_end_matches('/'));
        // Errors name the path without its points: one is the owner's home.
        let path = &unpointed(path);
        let resp = self
            .http
            .get(&url)
            .query(query)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .timeout(TIMEOUT)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("TfL {path}"))?;
        let status = resp.status();
        let body = resp.text().await.context("TfL body")?;
        if !status.is_success() {
            bail!(
                "TfL {path}: {status}: {}",
                body.chars().take(200).collect::<String>()
            );
        }
        serde_json::from_str(&body).with_context(|| format!("TfL {path}: not JSON"))
    }

    /// Ways from `from` to `to` (a NaPTAN id, or `lat,lon`), leaving at `at`.
    pub async fn plan(&self, from: &str, to: &str, at: DateTime<Utc>) -> Result<Vec<Route>> {
        let local = at.with_timezone(&London);
        let answer = self
            .get(
                &format!("/Journey/JourneyResults/{from}/to/{to}"),
                &[
                    ("mode", MODES.into()),
                    ("date", local.format("%Y%m%d").to_string()),
                    ("time", local.format("%H%M").to_string()),
                    ("timeIs", "Departing".into()),
                ],
            )
            .await?;
        Ok(routes(&answer))
    }

    /// What is due at `stop` now.
    pub async fn arrivals(&self, stop: &str) -> Result<Vec<Arrival>> {
        Ok(arrivals(
            &self
                .get(&format!("/StopPoint/{stop}/Arrivals"), &[])
                .await?,
        ))
    }

    /// The order `line` calls at its stations going `direction`.
    pub async fn stop_order(&self, line: &str, direction: &str) -> Result<StopOrder> {
        Ok(stop_order(
            &self
                .get(&format!("/Line/{line}/Route/Sequence/{direction}"), &[])
                .await?,
        ))
    }

    /// Which of `lines` (TfL ids) are not on Good Service.
    pub async fn troubles(&self, lines: &[String]) -> Result<Vec<LineStatus>> {
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        Ok(troubles(
            &self
                .get(&format!("/Line/{}/Status", lines.join(",")), &[])
                .await?,
        ))
    }
}
