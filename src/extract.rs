//! KDE's kitinerary-extractor, run once per message: the raw RFC 822 bytes on
//! stdin, a JSON-LD array of reservations on stdout. An email with nothing in
//! it answers `[]`, which is a result, not a failure.

use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// A large PDF ticket takes a second or two; this is a hang, not a slow read.
const TIMEOUT: Duration = Duration::from_secs(60);

/// What the extractor found, as the JSON text it printed (stored verbatim).
pub async fn extract(binary: &str, raw: &[u8], received_at: DateTime<Utc>) -> Result<String> {
    let mut child = Command::new(binary)
        // It writes a translation cache under $XDG_CACHE_HOME (~/.cache by
        // default); the pod's root filesystem is read-only, its temp dir is not.
        .env(
            "XDG_CACHE_HOME",
            std::env::temp_dir().join("kitinerary-cache"),
        )
        // "When this was received" settles a year-less date ("Thu 3 Dec").
        .arg("--context-date")
        .arg(received_at.to_rfc3339())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("starting {binary}"))?;
    let mut stdin = child.stdin.take().context("extractor stdin")?;
    let input = raw.to_vec();
    // Written beside the wait, so a large message cannot deadlock on a full pipe.
    let writer = tokio::spawn(async move {
        let r = stdin.write_all(&input).await;
        drop(stdin);
        r
    });
    let out = tokio::time::timeout(TIMEOUT, child.wait_with_output())
        .await
        .context("the extractor did not finish in time")??;
    writer.await.context("extractor stdin task")??;
    if !out.status.success() {
        bail!(
            "the extractor exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let text = String::from_utf8(out.stdout).context("the extractor printed non-UTF-8")?;
    if text.trim().is_empty() {
        return Ok("[]".to_string());
    }
    // Checked here so a store never holds something the itinerary cannot read;
    // "found nothing" is stored as exactly `[]`, which the queries test for.
    let found = serde_json::from_str::<Vec<serde_json::Value>>(&text)
        .context("the extractor printed something other than a JSON array")?;
    Ok(if found.is_empty() {
        "[]".to_string()
    } else {
        text
    })
}

/// The extractor's version line, which goes beside each result so a newer one
/// can re-read what an older one missed.
pub async fn version(binary: &str) -> Result<String> {
    let out = Command::new(binary)
        .arg("--version")
        .output()
        .await
        .with_context(|| format!("starting {binary}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || text.is_empty() {
        bail!("{binary} --version gave no version");
    }
    Ok(text)
}
