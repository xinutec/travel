//! Runtime configuration, read from the environment at startup.
//!
//! Secrets come from the environment (a k8s secret in deployment, a `.env`-style
//! shell locally). Nothing here is hard-coded.

use anyhow::{Context, Result};

#[derive(Clone, Debug)]
pub struct Config {
    /// MariaDB connection string, e.g. `mysql://travel:pw@host/travel`.
    pub database_url: String,
    /// Address to bind the HTTP server to.
    pub bind_addr: String,

    /// Directory of the built Angular bundle to serve (with SPA fallback). When
    /// unset the server is API-only — e.g. in dev, where `ng serve` proxies.
    pub static_dir: Option<String>,

    /// The Gmail link: unset, nothing is read, and the settings page says why.
    pub gmail: Option<GmailConfig>,
    /// Where Google answers; a test points them at a stand-in.
    pub google_token_url: String,
    pub gmail_base_url: String,
    /// The kitinerary-extractor binary.
    pub extractor: String,
    /// The Transitous server live status reads (`status/transitous.rs`).
    pub transitous_base_url: String,
    /// Where alerts about the owner's trains go (`alerts.rs`); unset, none are sent.
    pub ntfy: Option<NtfyConfig>,
    /// `POSITION_TOKEN`: what health's OwnTracks proxy presents when it hands
    /// over a fix (`routes/position.rs`); unset, no position is taken.
    pub position_token: Option<String>,

    /// HMAC key for signing session cookies.
    pub session_secret: String,
    /// Nextcloud base URL, e.g. `https://dash.xinutec.org` (no trailing slash).
    pub nc_base_url: String,
    /// OAuth2 client id + secret registered in Nextcloud for this app.
    pub nc_client_id: String,
    pub nc_client_secret: String,
    /// Must match the redirect URI registered for the OAuth2 client.
    pub nc_redirect_uri: String,
    /// DEV ONLY. When set, `/dev-login` mints a session for this user id with no
    /// Nextcloud round-trip. Unset in production, so the route stays unmounted.
    pub dev_login_user: Option<String>,
}

/// One person's Gmail, read with `gmail.readonly` (docs/design/overview.md §2).
#[derive(Clone, Debug)]
pub struct GmailConfig {
    /// The Nextcloud user whose trips these are. Nobody else sees them.
    pub owner: String,
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    /// What is read: a Gmail search, see [`DEFAULT_GMAIL_QUERY`].
    pub query: String,
    /// How far back the first run reads, in days.
    pub backfill_days: u32,
}

pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const GMAIL_BASE_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/";
pub const TRANSITOUS_BASE_URL: &str = "https://api.transitous.org";

/// Where Debian's `libkitinerary-bin` installs it on amd64.
pub const EXTRACTOR: &str = "/usr/lib/x86_64-linux-gnu/libexec/kf6/kitinerary-extractor";

/// The senders whose mail carries bookings, plus any Wallet pass. A new
/// provider is one more domain here.
pub const DEFAULT_GMAIL_QUERY: &str = "from:(eurostar.com OR thetrainline.com OR comms.trainline.com \
    OR sncf-voyageurs.com OR connect.sncf OR sncf-connect.com OR bahn.de OR oebb.at \
    OR sbb.ch OR ns.nl OR nsinternational.com OR trainpal.com OR greateranglia.co.uk \
    OR ryanair.com OR easyjet.com OR swiss.com OR britishairways.com OR ba.com \
    OR lufthansa.com OR united.com OR aircanada.ca OR airtransat.com OR booking.com \
    OR marriott.com OR eventbrite.com OR fresha.com OR ouigo.com) OR filename:pkpass";

fn env(key: &str) -> Result<String> {
    std::env::var(key).with_context(|| format!("missing required env var {key}"))
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

/// Minimum accepted `SESSION_SECRET` length. 32 chars ≈ 256 bits of key material.
pub const MIN_SESSION_SECRET_LEN: usize = 32;

/// The session secret is the HMAC key over the cookie. The id it signs is already
/// a 256-bit random DB-backed token, so a strong secret is defence-in-depth — but
/// there is no reason to accept a trivially weak key. Reject at boot.
pub fn check_session_secret(secret: &str) -> Result<()> {
    if secret.len() < MIN_SESSION_SECRET_LEN {
        anyhow::bail!(
            "SESSION_SECRET is too short ({} chars) — use at least {MIN_SESSION_SECRET_LEN} \
             (e.g. `openssl rand -hex 32`)",
            secret.len()
        );
    }
    Ok(())
}

/// Fail closed on the dev auth bypass. `/dev-login` mints a session with no
/// Nextcloud check, so it must never be reachable in a real deployment. Production
/// is the config that serves the static bundle (STATIC_DIR set); dev is API-only
/// with `ng serve` proxying /api. If the bypass is enabled alongside static
/// serving, that's a misconfiguration we refuse to boot on — a crashloop instead
/// of an open door.
pub fn check_dev_login_safe(dev_login_user: Option<&str>, static_dir: Option<&str>) -> Result<()> {
    if dev_login_user.is_some() && static_dir.is_some() {
        anyhow::bail!(
            "DEV_LOGIN_USER is set while serving a static bundle (STATIC_DIR) — the \
             /dev-login auth bypass must never be enabled in a production deployment"
        );
    }
    Ok(())
}

impl Config {
    pub fn from_env() -> Result<Self> {
        // Fail fast at boot if the NC base URL is malformed, rather than
        // panicking inside the /login handler at first request.
        let nc_base_url = env("NC_BASE_URL")?.trim_end_matches('/').to_string();
        let parsed = url::Url::parse(&nc_base_url)
            .with_context(|| format!("NC_BASE_URL is not a valid URL: {nc_base_url:?}"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
            anyhow::bail!("NC_BASE_URL must be an http(s) URL with a host: {nc_base_url:?}");
        }

        let session_secret = env("SESSION_SECRET")?;
        check_session_secret(&session_secret)?;

        let static_dir = std::env::var("STATIC_DIR").ok();
        let dev_login_user = std::env::var("DEV_LOGIN_USER").ok();
        check_dev_login_safe(dev_login_user.as_deref(), static_dir.as_deref())?;

        Ok(Self {
            database_url: env("DATABASE_URL")?,
            bind_addr: env_or("BIND_ADDR", "0.0.0.0:8080"),
            static_dir,
            gmail: gmail_from_env()?,
            google_token_url: env_or("GOOGLE_TOKEN_URL", GOOGLE_TOKEN_URL),
            gmail_base_url: env_or("GMAIL_BASE_URL", GMAIL_BASE_URL),
            extractor: env_or("KITINERARY_EXTRACTOR", EXTRACTOR),
            transitous_base_url: env_or("TRANSITOUS_BASE_URL", TRANSITOUS_BASE_URL),
            ntfy: ntfy_from(|k| std::env::var(k).ok()),
            position_token: std::env::var("POSITION_TOKEN")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            session_secret,
            nc_base_url,
            nc_client_id: env("NC_CLIENT_ID")?,
            nc_client_secret: env("NC_CLIENT_SECRET")?,
            nc_redirect_uri: env("NC_REDIRECT_URI")?,
            dev_login_user,
        })
    }
}

/// An ntfy server and the token travel posts with.
#[derive(Clone, Debug)]
pub struct NtfyConfig {
    pub url: String,
    pub token: String,
    /// `NTFY_PUBLIC_URL`: where the owner subscribes, for Settings to point
    /// at. Optional: `url` may be an in-cluster name no browser can reach.
    pub public_url: Option<String>,
}

/// Both of `NTFY_URL` and `NTFY_TOKEN`, or no alerts.
pub fn ntfy_from(get: impl Fn(&str) -> Option<String>) -> Option<NtfyConfig> {
    let value = |k: &str| get(k).filter(|v| !v.trim().is_empty());
    Some(NtfyConfig {
        url: value("NTFY_URL")?,
        token: value("NTFY_TOKEN")?,
        public_url: value("NTFY_PUBLIC_URL").map(|u| u.trim_end_matches('/').to_string()),
    })
}

/// All of the Gmail settings or none: half a link is a misconfiguration.
fn gmail_from_env() -> Result<Option<GmailConfig>> {
    gmail_from(|k| std::env::var(k).ok())
}

/// [`gmail_from_env`] over any lookup, so the rule is testable without
/// touching the process environment.
pub fn gmail_from(get: impl Fn(&str) -> Option<String>) -> Result<Option<GmailConfig>> {
    let value = |k: &str| get(k).filter(|v| !v.trim().is_empty());
    let keys = [
        "GMAIL_OWNER",
        "GOOGLE_CLIENT_ID",
        "GOOGLE_CLIENT_SECRET",
        "GOOGLE_REFRESH_TOKEN",
    ];
    let set: Vec<Option<String>> = keys.iter().map(|k| value(k)).collect();
    if set.iter().all(Option::is_none) {
        return Ok(None);
    }
    if let Some((missing, _)) = keys.iter().zip(&set).find(|(_, v)| v.is_none()) {
        anyhow::bail!("{missing} is unset, but other Gmail settings are set");
    }
    let mut set = set.into_iter().flatten();
    let mut next = || set.next().expect("all four are set");
    let (owner, client_id, client_secret, refresh_token) = (next(), next(), next(), next());
    let backfill_days = value("GMAIL_BACKFILL_DAYS")
        .unwrap_or_else(|| "365".into())
        .parse()
        .context("GMAIL_BACKFILL_DAYS is not a whole number of days")?;
    Ok(Some(GmailConfig {
        owner,
        client_id,
        client_secret,
        refresh_token,
        query: value("GMAIL_QUERY").unwrap_or_else(|| DEFAULT_GMAIL_QUERY.into()),
        backfill_days,
    }))
}
