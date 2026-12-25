//! What the loop keeps between minutes, one row per way (`commute`): the
//! day's station, the owner's walk to it, and the plan the screen shows.

use anyhow::Result;
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use sqlx::MySqlPool;

use super::{Before, Bound, Commute, StationWalk, Usual, Warned};
use crate::itinerary::Geo;

/// The screen shows a plan no older than this; an older one means the loop
/// stopped planning (the owner left).
pub const SHOWN_FOR: Duration = Duration::minutes(5);

/// The station a way boards at, as found on `day`.
#[derive(Debug, Clone)]
pub(super) struct Station {
    /// TfL's id.
    pub id: String,
    pub name: String,
    pub at: Option<Geo>,
    pub day: NaiveDate,
}

/// The owner's walk to the station and the way they usually go, and when
/// health was asked.
#[derive(Debug, Clone)]
pub(super) struct Measured {
    pub walk: StationWalk,
    /// Not known until health has seen enough journeys.
    pub usual: Option<Usual>,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Kept {
    pub station: Option<Station>,
    pub walk: Option<Measured>,
    /// The last plan, while a commute is on.
    pub plan: Option<Commute>,
    /// When the owner left where the way starts.
    pub left_at: Option<DateTime<Utc>>,
    /// When they reached the station, while they are there.
    pub there_since: Option<DateTime<Utc>>,
    /// What they were warned of today.
    pub warned: Option<Warned>,
}

impl Kept {
    /// The day's station, once it is known where that is.
    pub fn station_on(&self, day: NaiveDate) -> Option<(&Station, Geo)> {
        let s = self.station.as_ref().filter(|s| s.day == day)?;
        Some((s, s.at?))
    }

    /// With the commute ended: the day's station, the walk and what was told
    /// today stay.
    pub fn over(self) -> Kept {
        Kept {
            plan: None,
            left_at: None,
            there_since: None,
            ..self
        }
    }

    /// The last plan, as the rules for what comes next read it.
    pub fn before(&self) -> Option<Before> {
        let plan = self.plan.as_ref()?;
        Some(Before {
            phase: plan.phase,
            planned_at: plan.planned_at,
            left_at: self.left_at,
            first: plan.catches.first().cloned(),
        })
    }
}

#[derive(sqlx::FromRow)]
struct KeptRow {
    station: Option<String>,
    station_name: Option<String>,
    station_day: Option<NaiveDate>,
    station_lat: Option<f64>,
    station_lon: Option<f64>,
    walk: Option<String>,
    walk_at: Option<NaiveDateTime>,
    usual: Option<String>,
    warned: Option<String>,
    plan: Option<String>,
    left_at: Option<NaiveDateTime>,
    there_since: Option<NaiveDateTime>,
}

impl From<KeptRow> for Kept {
    /// A part that no longer reads (its shape changed) is taken as none: the
    /// loop makes each again.
    fn from(r: KeptRow) -> Kept {
        let at = r.station_lat.zip(r.station_lon);
        let named = r.station.zip(r.station_name).zip(r.station_day);
        let usual = r.usual.and_then(|u| serde_json::from_str(&u).ok());
        Kept {
            station: named.map(|((id, name), day)| Station {
                id,
                name,
                at: at.map(|(lat, lon)| Geo { lat, lon }),
                day,
            }),
            walk: r
                .walk
                .and_then(|w| serde_json::from_str(&w).ok())
                .zip(r.walk_at)
                .map(|(walk, at)| Measured {
                    walk,
                    usual,
                    at: at.and_utc(),
                }),
            plan: r.plan.and_then(|p| serde_json::from_str(&p).ok()),
            left_at: r.left_at.map(|t| t.and_utc()),
            there_since: r.there_since.map(|t| t.and_utc()),
            warned: r.warned.and_then(|w| serde_json::from_str(&w).ok()),
        }
    }
}

pub(super) async fn load(pool: &MySqlPool, user: &str, bound: Bound) -> Result<Kept> {
    let row: Option<KeptRow> = sqlx::query_as(
        "SELECT station, station_name, station_day, station_lat, station_lon, walk, walk_at, \
         usual, warned, plan, left_at, there_since FROM commute WHERE user_id = ? AND bound = ?",
    )
    .bind(user)
    .bind(bound.as_str())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(Kept::from).unwrap_or_default())
}

/// `phase` and `planned_at` are the plan's own, beside it to be asked for.
pub(super) async fn save(pool: &MySqlPool, user: &str, bound: Bound, kept: &Kept) -> Result<()> {
    let station = kept.station.as_ref();
    let at = station.and_then(|s| s.at);
    let walk = kept.walk.as_ref();
    let usual = walk.and_then(|w| w.usual.as_ref());
    let plan = kept.plan.as_ref();
    sqlx::query(
        "REPLACE INTO commute (user_id, bound, station, station_name, station_day, station_lat, \
         station_lon, walk, walk_at, usual, warned, phase, left_at, there_since, plan, \
         planned_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user)
    .bind(bound.as_str())
    .bind(station.map(|s| &s.id))
    .bind(station.map(|s| &s.name))
    .bind(station.map(|s| s.day))
    .bind(at.map(|g| g.lat))
    .bind(at.map(|g| g.lon))
    .bind(walk.map(|w| serde_json::to_string(&w.walk)).transpose()?)
    .bind(walk.map(|w| w.at.naive_utc()))
    .bind(usual.map(serde_json::to_string).transpose()?)
    .bind(
        kept.warned
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?,
    )
    .bind(plan.map(|p| p.phase.as_str()))
    .bind(kept.left_at.map(|t| t.naive_utc()))
    .bind(kept.there_since.map(|t| t.naive_utc()))
    .bind(plan.map(serde_json::to_string).transpose()?)
    .bind(plan.map(|p| p.planned_at.naive_utc()))
    .execute(pool)
    .await?;
    Ok(())
}

/// The plan the screen shows, if one was made in the last [`SHOWN_FOR`]; the
/// newer, should both ways have one.
pub async fn shown(pool: &MySqlPool, user: &str, now: DateTime<Utc>) -> Result<Option<Commute>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT plan FROM commute WHERE user_id = ? AND planned_at >= ? \
         ORDER BY planned_at DESC LIMIT 1",
    )
    .bind(user)
    .bind((now - SHOWN_FOR).naive_utc())
    .fetch_optional(pool)
    .await?;
    Ok(row
        .and_then(|(p,)| p)
        .and_then(|p| serde_json::from_str(&p).ok()))
}
