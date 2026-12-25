//! What the minute loop saw, planned and told, one row each, appended and
//! never changed: how a day went, and why an alert came when it did. The
//! tables the screen reads keep only the latest of each.
//!
//! ⚠ **No position is kept**, only distances to the places it was compared
//! with: health has the fixes. `prune.rs` drops rows by age.

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::MySqlPool;

use crate::alerts::Alert;
use crate::commute::{Bound, Commute, Here};
use crate::leave::Leave;
use crate::status::Status;
use crate::status::transitous::Run;

/// One thing that happened. A leg is named by its key.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Entry<'a> {
    /// A minute of a commute: where the owner was seen, and what came of it.
    Commute {
        #[serde(skip)]
        bound: Bound,
        here: &'a Here,
        left_at: Option<DateTime<Utc>>,
        outcome: Outcome<'a>,
    },
    /// A look-up of a train.
    Status {
        #[serde(skip)]
        leg: &'a str,
        run: Option<&'a Run>,
        board: Option<&'a Run>,
        status: Option<&'a Status>,
        error: Option<&'a str>,
    },
    /// The way to a leg's station; no plan when there, or none is in time.
    Leave {
        #[serde(skip)]
        leg: &'a str,
        plan: Option<&'a Leave>,
    },
    /// The way home after a leg; no plan when home.
    Homeward {
        #[serde(skip)]
        leg: &'a str,
        plan: Option<&'a Leave>,
    },
    /// A message sent, about a leg or a way of the commute.
    Alert {
        #[serde(skip)]
        about: &'a str,
        alert: &'a Alert,
    },
}

/// What a minute's planning of a commute came to.
#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome<'a> {
    Planned(&'a Commute),
    /// The commute that was on has ended.
    Over,
    /// Why there is no plan; the last one stands.
    Failed(String),
}

impl Entry<'_> {
    fn kind(&self) -> &'static str {
        match self {
            Entry::Commute { .. } => "commute",
            Entry::Status { .. } => "status",
            Entry::Leave { .. } => "leave",
            Entry::Homeward { .. } => "homeward",
            Entry::Alert { .. } => "alert",
        }
    }

    fn subject(&self) -> &str {
        match self {
            Entry::Commute { bound, .. } => bound.as_str(),
            Entry::Status { leg, .. } | Entry::Leave { leg, .. } | Entry::Homeward { leg, .. } => {
                leg
            }
            Entry::Alert { about, .. } => about,
        }
    }
}

/// Appends `entry`. A failure is logged and goes no further: the history is
/// about the loop's work and must not stop it.
pub async fn add(pool: &MySqlPool, user: &str, at: DateTime<Utc>, entry: &Entry<'_>) {
    if let Err(e) = insert(pool, user, at, entry).await {
        tracing::warn!(kind = entry.kind(), "history not written: {e:#}");
    }
}

async fn insert(pool: &MySqlPool, user: &str, at: DateTime<Utc>, entry: &Entry<'_>) -> Result<()> {
    sqlx::query("INSERT INTO history (user_id, at, kind, subject, entry) VALUES (?, ?, ?, ?, ?)")
        .bind(user)
        .bind(at.naive_utc())
        .bind(entry.kind())
        .bind(entry.subject())
        .bind(serde_json::to_string(entry)?)
        .execute(pool)
        .await?;
    Ok(())
}
