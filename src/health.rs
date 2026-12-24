//! Health's internal API (`health-api` holds the types): the owner's
//! position, read each minute, and how long their journeys take. The token names travel; health decides whose
//! data it reads.

use anyhow::{Context, Result};
use chrono::DateTime;
use health_api::v1;

use crate::config::HealthConfig;
use crate::itinerary::Geo;
use crate::position::{self, Position};

pub struct Health<'a> {
    pub http: &'a reqwest::Client,
    pub cfg: &'a HealthConfig,
}

impl Health<'_> {
    /// The owner's newest fix, as the phone reported it to health; `None`
    /// when health has none.
    pub async fn position(&self) -> Result<Option<v1::Position>> {
        self.http
            .get(format!("{}{}", self.cfg.url, v1::POSITION))
            .header(v1::TOKEN_HEADER, &self.cfg.token)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .context("health's position")
    }
}

impl Health<'_> {
    /// What the owner is doing, as health's decoded day says it, observed
    /// up to `until`; `None` when health has nothing for today.
    pub async fn now(&self) -> Result<Option<v1::Now>> {
        self.http
            .get(format!("{}{}", self.cfg.url, v1::NOW))
            .header(v1::TOKEN_HEADER, &self.cfg.token)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .context("health's now")
    }

    /// What health's days say about going from `from` to `to` by train.
    pub async fn journeys(&self, from: Geo, to: Geo) -> Result<v1::Journeys> {
        let q = [
            ("fromLat", from.lat.to_string()),
            ("fromLon", from.lon.to_string()),
            ("toLat", to.lat.to_string()),
            ("toLon", to.lon.to_string()),
        ];
        self.http
            .get(format!("{}{}", self.cfg.url, v1::JOURNEYS))
            .query(&q)
            .header(v1::TOKEN_HEADER, &self.cfg.token)
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .context("health's journeys")
    }
}

/// Reads the owner's position from health and keeps it, newest wins. A fix
/// with no sense in it (off the globe, no time) is dropped, not kept.
pub async fn pull_position(pool: &sqlx::MySqlPool, health: &Health<'_>, owner: &str) -> Result<()> {
    let Some(p) = health.position().await? else {
        return Ok(());
    };
    let valid = (-90.0..=90.0).contains(&p.lat) && (-180.0..=180.0).contains(&p.lon);
    let Some(taken) = DateTime::from_timestamp(p.taken_at, 0).filter(|_| valid) else {
        return Ok(());
    };
    let pos = Position {
        at: Geo {
            lat: p.lat,
            lon: p.lon,
        },
        taken,
        accuracy_m: p.accuracy_m,
    };
    position::store(pool, owner, pos).await
}
