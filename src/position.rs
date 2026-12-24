//! Where the owner last was: the phone's newest fix (OwnTracks, read from
//! health by `health.rs`), and the good one before it. The two together tell
//! a ride from a walk within a minute or two of its beginning.

use anyhow::Result;
use chrono::{DateTime, NaiveDateTime, Utc};
use sqlx::MySqlPool;

use crate::itinerary::Geo;
use crate::status::transitous::metres;

/// A fix vaguer than this says nothing of where on a walk the owner is:
/// underground, the phone guesses from masts, a kilometre off either way.
const VAGUE_M: f64 = 250.0;

/// A brisk walk, in metres a second: faster than that is not on foot for long.
const ON_FOOT: f64 = 2.5;

/// How far a fix may be off beyond its own word: between tall buildings a
/// walk can jump that far in a minute.
const SLIP_M: f64 = 200.0;

/// One fix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub at: Geo,
    pub taken: DateTime<Utc>,
    /// How far off it may be, when the phone says.
    pub accuracy_m: Option<f64>,
}

impl Position {
    /// How far off it may be, unless it is too vague to go by.
    fn margin(&self) -> Option<f64> {
        self.accuracy_m.filter(|m| *m <= VAGUE_M)
    }
}

/// The newest fix, and the good one before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub last: Position,
    pub before: Option<Position>,
}

impl Track {
    /// The track with `fix` come in. A late one (OwnTracks re-sends its
    /// queue) changes nothing.
    pub fn with(self, fix: Position) -> Track {
        if fix.taken <= self.last.taken {
            return self;
        }
        Track {
            last: fix,
            before: self.sure(),
        }
    }

    /// The newest fix good enough to go by.
    pub fn sure(&self) -> Option<Position> {
        self.last.margin().map(|_| self.last).or(self.before)
    }

    /// The last fix of the owner on foot, when they are riding since: they
    /// are farther from it than a walk could take them in the time, however
    /// far off the two may be.
    pub fn riding(&self) -> Option<DateTime<Utc>> {
        let before = self.before?;
        let margin = before.margin()? + self.last.margin()?;
        let seconds = (self.last.taken - before.taken).num_seconds() as f64;
        let on_foot = ON_FOOT * seconds + SLIP_M + margin;
        (metres(before.at, self.last.at) > on_foot).then_some(before.taken)
    }
}

#[derive(sqlx::FromRow)]
struct TrackRow {
    lat: f64,
    lon: f64,
    taken_at: NaiveDateTime,
    accuracy: Option<f64>,
    before_lat: Option<f64>,
    before_lon: Option<f64>,
    before_at: Option<NaiveDateTime>,
    before_accuracy: Option<f64>,
}

impl From<TrackRow> for Track {
    fn from(r: TrackRow) -> Track {
        let before = r.before_lat.zip(r.before_lon).zip(r.before_at);
        Track {
            last: Position {
                at: Geo {
                    lat: r.lat,
                    lon: r.lon,
                },
                taken: r.taken_at.and_utc(),
                accuracy_m: r.accuracy,
            },
            before: before.map(|((lat, lon), taken)| Position {
                at: Geo { lat, lon },
                taken: taken.and_utc(),
                accuracy_m: r.before_accuracy,
            }),
        }
    }
}

/// The owner's track, once a fix has come in.
pub async fn track(pool: &MySqlPool, user: &str) -> Result<Option<Track>> {
    let row: Option<TrackRow> = sqlx::query_as(
        "SELECT lat, lon, taken_at, accuracy, before_lat, before_lon, before_at, before_accuracy \
         FROM last_position WHERE user_id = ?",
    )
    .bind(user)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(Track::from))
}

/// The owner's newest fix.
pub async fn last(pool: &MySqlPool, user: &str) -> Result<Option<Position>> {
    Ok(track(pool, user).await?.map(|t| t.last))
}

/// Keeps `fix` as `user`'s newest, unless a newer one is kept already. Only
/// the minute loop writes, so reading first races with nothing.
pub async fn store(pool: &MySqlPool, user: &str, fix: Position) -> Result<()> {
    let next = match track(pool, user).await? {
        Some(t) => t.with(fix),
        None => Track {
            last: fix,
            before: None,
        },
    };
    let (last, before) = (next.last, next.before);
    sqlx::query(
        "REPLACE INTO last_position (user_id, lat, lon, taken_at, accuracy, \
         before_lat, before_lon, before_at, before_accuracy) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user)
    .bind(last.at.lat)
    .bind(last.at.lon)
    .bind(last.taken.naive_utc())
    .bind(last.accuracy_m)
    .bind(before.map(|b| b.at.lat))
    .bind(before.map(|b| b.at.lon))
    .bind(before.map(|b| b.taken.naive_utc()))
    .bind(before.and_then(|b| b.accuracy_m))
    .execute(pool)
    .await?;
    Ok(())
}
