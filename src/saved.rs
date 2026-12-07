//! The owner's own places, as they set them in Settings: home, where the way
//! home after a journey's last train goes, and work; the weekday commute runs
//! between the two. Never inferred: health infers both, but an office move
//! counts here the day it is set.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::MySqlPool;
use ts_rs::TS;

use crate::itinerary::Geo;
use crate::status::transitous::Transitous;

/// Which of the owner's places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Role {
    Home,
    Work,
}

impl Role {
    /// As stored, and as the URL names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Home => "home",
            Role::Work => "work",
        }
    }

    /// What a place is called before the owner names it.
    fn fallback(self) -> &'static str {
        match self {
            Role::Home => "Home",
            Role::Work => "Work",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedPlace {
    /// As the owner picked it: "10 Example Road, Camden".
    pub label: String,
    pub lat: f64,
    pub lon: f64,
}

impl SavedPlace {
    pub fn geo(&self) -> Geo {
        Geo {
            lat: self.lat,
            lon: self.lon,
        }
    }
}

pub async fn get(pool: &MySqlPool, user: &str, role: Role) -> Result<Option<SavedPlace>> {
    let row: Option<(String, f64, f64)> =
        sqlx::query_as("SELECT label, lat, lon FROM saved_place WHERE user_id = ? AND role = ?")
            .bind(user)
            .bind(role.as_str())
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(label, lat, lon)| SavedPlace { label, lat, lon }))
}

pub async fn set(pool: &MySqlPool, user: &str, role: Role, place: &SavedPlace) -> Result<()> {
    sqlx::query("REPLACE INTO saved_place (user_id, role, label, lat, lon) VALUES (?, ?, ?, ?, ?)")
        .bind(user)
        .bind(role.as_str())
        .bind(&place.label)
        .bind(place.lat)
        .bind(place.lon)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn clear(pool: &MySqlPool, user: &str, role: Role) -> Result<()> {
    sqlx::query("DELETE FROM saved_place WHERE user_id = ? AND role = ?")
        .bind(user)
        .bind(role.as_str())
        .execute(pool)
        .await?;
    Ok(())
}

/// The places Transitous's geocoder finds for `text`, to pick from:
/// "10 Example Road, Camden, Greater London".
pub fn places(answer: &Value) -> Vec<SavedPlace> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?;
            let areas: Vec<&str> = p
                .get("areas")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|a| {
                    a.get("default").and_then(Value::as_bool) == Some(true)
                        || a.get("matched").and_then(Value::as_bool) == Some(true)
                })
                .filter_map(|a| a.get("name")?.as_str())
                .filter(|a| *a != name)
                .collect();
            // The two most specific areas: "Brent, Greater London", not on
            // to the country.
            let label = std::iter::once(name)
                .chain(areas.into_iter().rev().take(2))
                .collect::<Vec<_>>()
                .join(", ");
            Some(SavedPlace {
                label,
                lat: p.get("lat")?.as_f64()?,
                lon: p.get("lon")?.as_f64()?,
            })
        })
        .fold(Vec::new(), |mut out: Vec<SavedPlace>, h| {
            if !out.iter().any(|o| o.label == h.label) {
                out.push(h);
            }
            out
        })
}

/// Looks `text` up with Transitous's geocoder, places near `near` first.
pub async fn search(
    client: &Transitous<'_>,
    text: &str,
    near: Option<Geo>,
) -> Result<Vec<SavedPlace>> {
    Ok(places(&client.geocode(text, near).await?))
}

/// A place exactly at `at`. It keeps the name already given (the street
/// searched before pinning, or one the owner typed); a first one is named after
/// the nearest address, as reverse look-ups name the nearest thing, not the
/// building.
pub async fn pinned(
    client: &Transitous<'_>,
    role: Role,
    at: Geo,
    kept: Option<String>,
) -> Result<SavedPlace> {
    let label = match kept {
        Some(l) => l,
        None => {
            let answer = client.reverse(at).await?;
            let addresses: Vec<Value> = answer
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("ADDRESS"))
                .cloned()
                .collect();
            places(&Value::Array(addresses))
                .into_iter()
                .next()
                .map_or_else(|| role.fallback().to_string(), |h| h.label)
        }
    };
    Ok(SavedPlace {
        label,
        lat: at.lat,
        lon: at.lon,
    })
}
