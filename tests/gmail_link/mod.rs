//! The Gmail link the Gmail tests share; only they include it.

use travel::config::GmailConfig;

/// A Gmail link for `owner` that reaches nothing until a test points the
/// Google URLs at a stand-in.
pub fn gmail(owner: &str) -> GmailConfig {
    GmailConfig {
        owner: owner.into(),
        client_id: "id".into(),
        client_secret: "secret".into(),
        refresh_token: "token".into(),
        query: "from:rail.example".into(),
        backfill_days: 30,
    }
}
