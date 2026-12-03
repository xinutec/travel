//! travel's backend entry point: load config, connect the database, migrate,
//! start the Gmail reading and the session sweep, serve. All logic lives
//! in the `travel` library crate.

use anyhow::Result;
use tracing_subscriber::EnvFilter;
use travel::{config::Config, db, gmail, routes, session, state::AppState, status};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = Config::from_env()?;
    if cfg.gmail.is_none() {
        tracing::warn!(
            "Gmail is not linked (GMAIL_OWNER and the GOOGLE_* keys) — no mail will be read"
        );
    }
    let pool = db::connect(&cfg.database_url).await?;
    db::migrate(&pool).await?;

    // Hourly sweep of expired login sessions (lazily-expired otherwise, so
    // abandoned sessions would accumulate). Auth artifacts, not user data.
    let session_pool = pool.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            tick.tick().await;
            match session::sweep_expired(&session_pool).await {
                Ok(n) if n > 0 => tracing::info!("sessions: swept {n} expired"),
                Ok(_) => {}
                Err(e) => tracing::warn!("session sweep failed: {e:#}"),
            }
        }
    });

    // So a hung Google or Nextcloud cannot hold a request or a sync forever.
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .user_agent("travel.xinutec.org")
        .build()?;
    let bind_addr = cfg.bind_addr.clone();
    let state = AppState::new(pool, cfg, http);
    tokio::spawn(gmail::sync::periodic(state.clone()));
    tokio::spawn(status::poll::periodic(state.clone()));
    let app = routes::router(state);

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!("travel listening on {bind_addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
