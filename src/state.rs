//! Shared application state.
//!
//! The login in progress is NOT held here: it rides in a signed cookie
//! (`pending_login`), so it survives a restart and does not assume one pod.

use std::sync::{Arc, Mutex};

use sqlx::MySqlPool;

use crate::config::Config;

/// How far a running Gmail read has come: messages fetched, of how many new.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncProgress {
    pub done: u32,
    pub total: u32,
}

type Syncing = Arc<Mutex<Option<SyncProgress>>>;

#[derive(Clone)]
pub struct AppState {
    pub pool: MySqlPool,
    pub cfg: Arc<Config>,
    pub http: reqwest::Client,
    /// In memory, per pod: a run in progress is a fact about this process.
    /// There is one Gmail link, so one run at a time.
    syncing: Syncing,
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

    pub fn sync_progress(&self) -> Option<SyncProgress> {
        *self.syncing.lock().expect("sync state poisoned")
    }
}
