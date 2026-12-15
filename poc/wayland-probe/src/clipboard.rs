use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardContent {
    Empty,
    Text(String),
    NonText(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureOutcome {
    Selected { text: String, elapsed_ms: u128 },
    NoSelection { waited_ms: u128 },
}

pub fn make_sentinel() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("__QW_PROBE_SENTINEL_{nanos}_{}__", std::process::id())
}

pub fn classify_mime_types(raw_types: &str) -> Vec<String> {
    raw_types
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

pub fn has_plain_text_mime(mime_types: &[String]) -> bool {
    mime_types.iter().any(|m| {
        m.eq_ignore_ascii_case("text/plain;charset=utf-8")
            || m.eq_ignore_ascii_case("text/plain")
            || m.eq_ignore_ascii_case("UTF8_STRING")
            || m.eq_ignore_ascii_case("STRING")
    })
}

pub fn classify_capture_poll(sentinel: &str, observed: Option<&str>) -> Option<String> {
    match observed {
        Some(text) if text != sentinel && !text.is_empty() => Some(text.to_owned()),
        _ => None,
    }
}

pub async fn list_mime_types() -> Result<Vec<String>> {
    let output = tokio::time::timeout(
        Duration::from_secs(2),
        Command::new("wl-paste")
            .arg("--list-types")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .context("timed out running wl-paste --list-types")?
    .context("failed to spawn wl-paste --list-types")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("Nothing is copied") || stderr.contains("No selection") {
            return Ok(Vec::new());
        }
        return Ok(Vec::new());
    }

    Ok(classify_mime_types(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

pub async fn read_text() -> Result<Option<String>> {
    let output = tokio::time::timeout(
        Duration::from_secs(2),
        Command::new("wl-paste")
            .args(["--no-newline", "--type", "text/plain;charset=utf-8"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .context("timed out running wl-paste")?
    .context("failed to spawn wl-paste")?;

    if output.status.success() {
        return Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()));
    }

    // Fallback to generic text/plain if utf-8 MIME isn't offered verbatim.
    let fallback = tokio::time::timeout(
        Duration::from_secs(2),
        Command::new("wl-paste")
            .args(["--no-newline", "--type", "text/plain"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .context("timed out running wl-paste fallback")?
    .context("failed to spawn wl-paste fallback")?;

    if fallback.status.success() {
        return Ok(Some(String::from_utf8_lossy(&fallback.stdout).into_owned()));
    }

    Ok(None)
}

pub async fn snapshot() -> Result<ClipboardContent> {
    let types = list_mime_types().await?;
    if types.is_empty() {
        return Ok(ClipboardContent::Empty);
    }
    if has_plain_text_mime(&types) {
        match read_text().await? {
            Some(text) => Ok(ClipboardContent::Text(text)),
            None => Ok(ClipboardContent::Empty),
        }
    } else {
        Ok(ClipboardContent::NonText(types))
    }
}

pub async fn write_text(text: &str) -> Result<()> {
    // IMPORTANT: stdout/stderr MUST be null (not piped) because wl-copy forks a background
    // Wayland clipboard-owner process that inherits open pipe FDs; piping stderr would deadlock.
    let mut child = Command::new("wl-copy")
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to spawn wl-copy")?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .await
            .context("failed to write text to wl-copy stdin")?;
        drop(stdin);
    }

    let status = tokio::time::timeout(Duration::from_secs(2), child.wait())
        .await
        .context("timed out waiting for wl-copy to fork/exit")?
        .context("failed waiting for wl-copy")?;
    if !status.success() {
        bail!("wl-copy failed with status {status}");
    }
    Ok(())
}

pub async fn clear() -> Result<()> {
    let status = Command::new("wl-copy")
        .arg("--clear")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .context("failed to spawn wl-copy --clear")?;
    if !status.success() {
        bail!("wl-copy --clear failed with {status}");
    }
    Ok(())
}

pub async fn restore_snapshot(previous: &ClipboardContent) -> Result<()> {
    match previous {
        ClipboardContent::Text(text) => write_text(text).await,
        ClipboardContent::Empty => clear().await,
        ClipboardContent::NonText(mimes) => {
            println!(
                "[clipboard] previous clipboard had non-text MIME types ({mimes:?}); skipping conservative text restore"
            );
            Ok(())
        }
    }
}

pub async fn wait_for_capture_change(
    sentinel: &str,
    timeout: Duration,
    poll_interval: Duration,
) -> Result<CaptureOutcome> {
    let started = Instant::now();
    loop {
        let current = read_text().await?;
        if let Some(selected) = classify_capture_poll(sentinel, current.as_deref()) {
            return Ok(CaptureOutcome::Selected {
                text: selected,
                elapsed_ms: started.elapsed().as_millis(),
            });
        }
        if started.elapsed() >= timeout {
            return Ok(CaptureOutcome::NoSelection {
                waited_ms: started.elapsed().as_millis(),
            });
        }
        tokio::time::sleep(poll_interval).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_plain_text_mime_variants() {
        let mimes = classify_mime_types("text/html\ntext/plain;charset=utf-8\n");
        assert!(has_plain_text_mime(&mimes));

        let image_only = classify_mime_types("image/png\nimage/jpeg\n");
        assert!(!has_plain_text_mime(&image_only));

        let empty = classify_mime_types("\n   \n");
        assert!(empty.is_empty());
        assert!(!has_plain_text_mime(&empty));
    }

    #[test]
    fn classifies_sentinel_capture_correctly() {
        let sentinel = "__QW_PROBE_SENTINEL_123__";
        assert_eq!(classify_capture_poll(sentinel, None), None);
        assert_eq!(classify_capture_poll(sentinel, Some("")), None);
        assert_eq!(classify_capture_poll(sentinel, Some(sentinel)), None);
        assert_eq!(
            classify_capture_poll(sentinel, Some("hello world")),
            Some("hello world".to_owned())
        );
    }

    #[test]
    fn sentinel_format_is_unique_and_prefixed() {
        let s = make_sentinel();
        assert!(s.starts_with("__QW_PROBE_SENTINEL_"));
        assert!(s.ends_with("__"));
    }
}
