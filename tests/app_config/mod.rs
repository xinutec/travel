//! The one app configuration the tests start from: nothing reachable, no Gmail
//! link. A test states only what it changes (`Config { gmail: …, ..config() }`),
//! so a new setting is added here and nowhere else.

use travel::config::Config;

pub fn config() -> Config {
    Config {
        database_url: "unused".into(),
        bind_addr: "0.0.0.0:0".into(),
        static_dir: None,
        gmail: None,
        google_token_url: "http://127.0.0.1:1/".into(),
        gmail_base_url: "http://127.0.0.1:1/".into(),
        extractor: "/nonexistent".into(),
        transitous_base_url: "http://127.0.0.1:1".into(),
        tfl_base_url: "http://127.0.0.1:1".into(),
        ntfy: None,
        health: None,
        session_secret: "test-session-secret-at-least-32-chars!".into(),
        nc_base_url: "https://nc.example".into(),
        nc_client_id: "test-client".into(),
        nc_client_secret: "test-secret".into(),
        nc_redirect_uri: "https://travel.example/auth/callback".into(),
        dev_login_user: None,
    }
}
