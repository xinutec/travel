//! Shared application state.
//!
//! The login in progress is NOT held here: it rides in a signed cookie
//! (`pending_login`), so it survives a restart and does not assume one pod.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::NaiveDate;

use sqlx::MySqlPool;

use crate::config::Config;
use crate::tfl::StopOrder;

/// How far a running Gmail read has come: messages fetched, of how many new.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncProgress {
    pub done: u32,
    pub total: u32,
}

type Syncing = Arc<Mutex<Option<SyncProgress>>>;

/// TfL's stop orders by line and direction, with the day each was read.
type StopOrders = Arc<Mutex<HashMap<(String, String), (NaiveDate, StopOrder)>>>;

#[derive(Clone)]
pub struct AppState {
    pub pool: MySqlPool,
    pub cfg: Arc<Config>,
    pub http: reqwest::Client,
    /// In memory, per pod: a run in progress is a fact about this process.
    /// There is one Gmail link, so one run at a time.
    syncing: Syncing,
    /// A line's stop order changes with the timetable, not by the minute:
    /// read once a day, not on every plan.
    stop_orders: StopOrders,
}

/// Holds the one running sync; dropping it, however the run ended, frees it.
pub struct SyncGuard {
    syncing: Syncing,
}

impl Drop for SyncGuard {
    fn drop(&mut self) {
        *self.syncing.lock().expect("sync state poisoned") = None;
    }
}

impl AppState {
    pub fn new(pool: MySqlPool, cfg: Config, http: reqwest::Client) -> Self {
        Self {
            pool,
            cfg: Arc::new(cfg),
            http,
            syncing: Arc::default(),
            stop_orders: Arc::default(),
        }
    }

    /// `None` while a run is already going.
    pub fn begin_sync(&self) -> Option<SyncGuard> {
        let mut s = self.syncing.lock().expect("sync state poisoned");
        if s.is_some() {
            return None;
        }
        *s = Some(SyncProgress::default());
        Some(SyncGuard {
            syncing: Arc::clone(&self.syncing),
        })
    }

    pub fn set_sync_progress(&self, done: u32, total: u32) {
        if let Some(p) = self.syncing.lock().expect("sync state poisoned").as_mut() {
            *p = SyncProgress { done, total };
        }
    }

    /// The stop order kept for `key`, if read on `day`.
    pub fn stop_order(&self, key: &(String, String), day: NaiveDate) -> Option<StopOrder> {
        let kept = self.stop_orders.lock().expect("stop orders poisoned");
        kept.get(key)
            .filter(|(d, _)| *d == day)
            .map(|(_, o)| o.clone())
    }

    pub fn keep_stop_order(&self, key: (String, String), day: NaiveDate, order: StopOrder) {
        let mut kept = self.stop_orders.lock().expect("stop orders poisoned");
        kept.insert(key, (day, order));
    }

    pub fn sync_progress(&self) -> Option<SyncProgress> {
        *self.syncing.lock().expect("sync state poisoned")
    }
}
