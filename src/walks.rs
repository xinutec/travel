//! The walk between two stations on one journey (Paris Est to Gare du Nord),
//! as Transitous routes it on foot: planned once per pair of stations and
//! kept, as stations do not move, and sent with the leg it leads to, so the
//! phone has it offline. One too [`far`] is no way to change trains, and the
//! way is planned by public transport instead (`leave.rs`).

use std::collections::HashMap;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::MySqlPool;
use ts_rs::TS;

use crate::change::pairs;
use crate::itinerary::{Geo, Kind, Leg};
use crate::state::AppState;
use crate::status::transitous::Transitous;

/// Longer than this on foot, in minutes, is too far: with a suitcase, and a
/// train to catch.
const FAR: u32 = 25;
/// Points kept of the route's line: plenty for a sketch on a phone.
const LINE_POINTS: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Walk {
    /// The station walked from.
    pub from: String,
    pub minutes: u32,
    pub metres: u32,
    /// The named streets, in order, once each.
    pub via: Vec<String>,
    /// The way has stairs.
    pub stairs: bool,
    /// The route, `[lat, lon]`, thinned for drawing.
    pub line: Vec<[f64; 2]>,
}

/// A Google-style encoded polyline at `precision` decimal places.
pub fn decode(points: &str, precision: u32) -> Vec<[f64; 2]> {
    let scale = 10f64.powi(i32::try_from(precision).unwrap_or(5));
    let mut out = Vec::new();
    let (mut lat, mut lon) = (0i64, 0i64);
    let mut bytes = points.bytes();
    let mut next = || -> Option<i64> {
        let (mut shift, mut result) = (0u32, 0i64);
        loop {
            let b = i64::from(bytes.next()?) - 63;
            result |= (b & 0x1f) << shift;
            shift += 5;
            if b < 0x20 {
                break;
            }
        }
        Some(if result & 1 == 1 {
            !(result >> 1)
        } else {
            result >> 1
        })
    };
    while let (Some(dlat), Some(dlon)) = (next(), next()) {
        lat += dlat;
        lon += dlon;
        #[expect(
            clippy::cast_precision_loss,
            reason = "coordinates at 1e-6 degrees are far inside f64's 52 bits"
        )]
        out.push([lat as f64 / scale, lon as f64 / scale]);
    }
    out
}

/// At most `max` points, the ends kept.
fn thin(line: Vec<[f64; 2]>, max: usize) -> Vec<[f64; 2]> {
    if line.len() <= max || max < 2 {
        return line;
    }
    let last = line.len() - 1;
    (0..max).map(|i| line[i * last / (max - 1)]).collect()
}

/// The walk in a Transitous plan answer on foot, from the station `from`.
pub fn read(plan: &Value, from: &str) -> Option<Walk> {
    let way = plan.get("direct")?.as_array()?.first()?;
    let leg = way.get("legs")?.as_array()?.first()?;
    let steps = leg.get("steps").and_then(Value::as_array);
    let mut via: Vec<String> = Vec::new();
    let mut stairs = false;
    for s in steps.into_iter().flatten() {
        stairs |= s.get("relativeDirection").and_then(Value::as_str) == Some("STAIRS");
        if let Some(name) = s
            .get("streetName")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            && !via.iter().any(|v| v == name)
        {
            via.push(name.to_string());
        }
    }
    let geom = leg.get("legGeometry")?;
    let precision = geom.get("precision").and_then(Value::as_u64).unwrap_or(5);
    let line = decode(
        geom.get("points")?.as_str()?,
        u32::try_from(precision).ok()?,
    );
    let secs = way.get("duration")?.as_f64()?;
    let metres = leg.get("distance").and_then(Value::as_f64).unwrap_or(0.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a walk's seconds and metres are small and not negative"
    )]
    Some(Walk {
        from: from.to_string(),
        minutes: (secs / 60.0).ceil() as u32,
        metres: metres.round() as u32,
        via,
        stairs,
        line: thin(line, LINE_POINTS),
    })
}

/// A change of station on one journey, both stations placed.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossing {
    /// The station the train before comes in at.
    pub from: String,
    pub from_at: Geo,
    /// The station the next one leaves from.
    pub to: String,
    pub to_at: Geo,
    /// The next one, by index.
    pub onward: usize,
}

impl Crossing {
    fn between(a: &Leg, b: &Leg, onward: usize) -> Option<Self> {
        // How long it takes to get out of an airport, nobody says.
        if [a, b].iter().any(|l| l.kind == Kind::Flight) {
            return None;
        }
        let (from, to) = (a.to.as_ref()?, b.from.as_ref()?);
        (!from.name.eq_ignore_ascii_case(&to.name)).then_some(())?;
        Some(Self {
            from: from.name.clone(),
            from_at: from.geo?,
            to: to.name.clone(),
            to_at: to.geo?,
            onward,
        })
    }

    fn key(&self) -> (String, String) {
        (self.from.clone(), self.to.clone())
    }
}

/// The changes of station in `legs`.
pub fn crossings(legs: &[Leg]) -> Vec<Crossing> {
    pairs(legs)
        .into_iter()
        .filter_map(|(a, b)| Crossing::between(&legs[a], &legs[b], b))
        .collect()
}

/// The walks known, by (from station, to station). A pair planned with no
/// way on foot is kept as none, so it is not asked again.
pub type Known = HashMap<(String, String), Option<Walk>>;

pub async fn known(pool: &MySqlPool) -> Result<Known> {
    let rows: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT from_name, to_name, route FROM walk_route")
            .fetch_all(pool)
            .await?;
    rows.into_iter()
        .map(|(f, t, r)| {
            let walk = r
                .map(|j| serde_json::from_str(&j))
                .transpose()
                .with_context(|| format!("stored walk {f} → {t}"))?;
            Ok(((f, t), walk))
        })
        .collect()
}

/// Gives each leg reached by a change of station its walk, where it is one.
pub fn attach(legs: &mut [Leg], known: &Known) {
    for c in crossings(legs) {
        let walk = known.get(&c.key()).cloned().flatten();
        legs[c.onward].walk = walk.filter(|w| w.minutes <= FAR);
    }
}

/// The changes of station in `legs` that are too far to walk. One whose walk
/// is not planned yet is not among them.
pub fn far(legs: &[Leg], known: &Known) -> Vec<Crossing> {
    crossings(legs)
        .into_iter()
        .filter(|c| {
            known
                .get(&c.key())
                .is_some_and(|w| w.as_ref().is_none_or(|w| w.minutes > FAR))
        })
        .collect()
}

/// Plans, once, each change of station in `legs`, the owner's itinerary, that is not
/// planned yet.
pub async fn ensure(app: &AppState, legs: &[Leg]) -> Result<usize> {
    let known = known(&app.pool).await?;
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let mut done = 0;
    for c in crossings(legs) {
        if known.contains_key(&c.key()) {
            continue;
        }
        let walk = read(&client.walk(c.from_at, c.to_at).await?, &c.from);
        sqlx::query("REPLACE INTO walk_route (from_name, to_name, route) VALUES (?, ?, ?)")
            .bind(&c.from)
            .bind(&c.to)
            .bind(walk.as_ref().map(serde_json::to_string).transpose()?)
            .execute(&app.pool)
            .await?;
        done += 1;
    }
    Ok(done)
}
