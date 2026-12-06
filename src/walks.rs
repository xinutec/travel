//! The walk between two stations on one journey (Paris Est to Gare du Nord),
//! as Transitous routes it on foot: planned once per pair of stations and
//! kept, as stations do not move, and sent with the leg it leads to, so the
//! phone has it offline.

use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::Duration;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::MySqlPool;
use ts_rs::TS;

use crate::itinerary::{Leg, Place};
use crate::state::AppState;
use crate::status::transitous::Transitous;

/// A change of station is part of one journey when the next train leaves
/// within this of the last one arriving.
const CHANGE_WITHIN: Duration = Duration::hours(6);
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

/// The changes of station within a journey: the place a train arrives and
/// the place the next one leaves from, when they differ, both placed.
pub fn changes(legs: &[Leg]) -> Vec<(&Place, &Leg)> {
    let mut out = Vec::new();
    for pair in legs.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (Some(end), Some(start)) = (a.ends.instant(), b.starts.instant()) else {
            continue;
        };
        let (Some(to), Some(from)) = (a.to.as_ref(), b.from.as_ref()) else {
            continue;
        };
        if a.cancelled || start < end || start - end > CHANGE_WITHIN {
            continue;
        }
        if to.name.eq_ignore_ascii_case(&from.name) || to.geo.is_none() || from.geo.is_none() {
            continue;
        }
        out.push((to, b));
    }
    out
}

fn pair_key(from: &str, to: &str) -> (String, String) {
    (from.to_string(), to.to_string())
}

/// The walks known, by (from station, to station). A pair planned with no
/// way on foot is kept as none, so it is not asked again.
pub async fn known(pool: &MySqlPool) -> Result<HashMap<(String, String), Option<Walk>>> {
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

/// Gives each leg reached by a change of station its walk, where known.
pub fn attach(legs: &mut [Leg], known: &HashMap<(String, String), Option<Walk>>) {
    let found: Vec<(usize, Walk)> = changes(legs)
        .into_iter()
        .filter_map(|(from, onward)| {
            let to = onward.from.as_ref()?;
            let walk = known.get(&pair_key(&from.name, &to.name))?.clone()?;
            let i = legs.iter().position(|l| std::ptr::eq(l, onward))?;
            Some((i, walk))
        })
        .collect();
    for (i, walk) in found {
        legs[i].walk = Some(walk);
    }
}

/// Plans, once, each change of station on the owner's trips not planned yet.
pub async fn ensure(app: &AppState, user: &str) -> Result<usize> {
    let legs = crate::trips::itinerary(&app.pool, user).await?;
    ensure_with(app, &legs).await
}

/// [`ensure`] over an itinerary already built: the minute loop builds
/// one per tick for all its steps.
pub async fn ensure_with(app: &AppState, legs: &[crate::itinerary::Leg]) -> Result<usize> {
    let known = known(&app.pool).await?;
    let client = Transitous {
        http: &app.http,
        base: &app.cfg.transitous_base_url,
    };
    let mut done = 0;
    for (from, onward) in changes(legs) {
        let Some(to) = onward.from.as_ref() else {
            continue;
        };
        if known.contains_key(&pair_key(&from.name, &to.name)) {
            continue;
        }
        let (Some(a), Some(b)) = (from.geo, to.geo) else {
            continue;
        };
        let walk = read(&client.walk(a, b).await?, &from.name);
        sqlx::query("REPLACE INTO walk_route (from_name, to_name, route) VALUES (?, ?, ?)")
            .bind(&from.name)
            .bind(&to.name)
            .bind(walk.as_ref().map(serde_json::to_string).transpose()?)
            .execute(&app.pool)
            .await?;
        done += 1;
    }
    Ok(done)
}
