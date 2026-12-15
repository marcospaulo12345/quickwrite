use std::fs;
use std::path::{Path, PathBuf};

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::default_state_dir;
use crate::core::Operation;

pub const LOG_FILE_PREFIX: &str = "quickwrite.log";
pub const MAX_RETAINED_LOG_FILES: usize = 5;

/// Strict metadata-only audit event.
///
/// By construction of the type system, this struct has NO fields for user input text,
/// model output text, clipboard contents, or API credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEvent {
    pub operation: Operation,
    pub provider_id: String,
    pub model_id: String,
    pub latency_ms: u64,
    pub input_chars: usize,
    pub output_chars: usize,
    pub outcome: AuditOutcome,
    pub error_kind: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AuditOutcome {
    Success,
    NoSelection,
    FallbackClipboard,
    Cancelled,
    Error,
}

impl AuditOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditOutcome::Success => "success",
            AuditOutcome::NoSelection => "no_selection",
            AuditOutcome::FallbackClipboard => "fallback_clipboard",
            AuditOutcome::Cancelled => "cancelled",
            AuditOutcome::Error => "error",
        }
    }
}

pub fn default_log_dir() -> PathBuf {
    default_state_dir().join("logs")
}

/// Keeps at most `max_files` newest log files matching `prefix` inside `log_dir`.
pub fn prune_old_log_files(
    log_dir: &Path,
    prefix: &str,
    max_files: usize,
) -> std::io::Result<usize> {
    if !log_dir.exists() {
        return Ok(0);
    }

    let mut matching: Vec<(String, PathBuf)> = fs::read_dir(log_dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(prefix) {
                Some((name, path))
            } else {
                None
            }
        })
        .collect();

    // Daily rolling filenames are `quickwrite.log.YYYY-MM-DD`, so lexical descending order
    // puts the newest files first cleanly and deterministically.
    matching.sort_by(|a, b| b.0.cmp(&a.0));

    let mut removed = 0usize;
    for (_, old_path) in matching.into_iter().skip(max_files) {
        if fs::remove_file(old_path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

pub struct LoggingGuard {
    pub log_dir: PathBuf,
    _worker_guard: WorkerGuard,
}

pub fn init_logging(log_dir: PathBuf) -> std::io::Result<LoggingGuard> {
    fs::create_dir_all(&log_dir)?;
    let _ = prune_old_log_files(&log_dir, LOG_FILE_PREFIX, MAX_RETAINED_LOG_FILES);

    let file_appender = tracing_appender::rolling::daily(&log_dir, LOG_FILE_PREFIX);
    let (non_blocking, worker_guard) = tracing_appender::non_blocking(file_appender);

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_ansi(false).with_writer(non_blocking))
        .try_init();

    tracing::info!(
        target: "quickwrite::lifecycle",
        log_dir = %log_dir.display(),
        max_retained_files = MAX_RETAINED_LOG_FILES,
        "sanitized logging initialized"
    );

    Ok(LoggingGuard {
        log_dir,
        _worker_guard: worker_guard,
    })
}

pub fn log_audit_event(event: &AuditEvent) {
    tracing::info!(
        target: "quickwrite::audit",
        operation = event.operation.as_id(),
        provider = %event.provider_id,
        model = %event.model_id,
        latency_ms = event.latency_ms,
        input_chars = event.input_chars,
        output_chars = event.output_chars,
        outcome = event.outcome.as_str(),
        error_kind = event.error_kind.as_deref().unwrap_or("none"),
        "operation_completed"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_log_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "quickwrite-log-test-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prunes_oldest_logs_beyond_retention_limit() {
        let dir = unique_log_dir("prune");
        for day in 1..=8 {
            let path = dir.join(format!("quickwrite.log.2026-12-{day:02}"));
            fs::write(path, "metadata\n").unwrap();
        }
        // Unrelated file must not be touched.
        let keep_other = dir.join("other.txt");
        fs::write(&keep_other, "keep").unwrap();

        let removed = prune_old_log_files(&dir, LOG_FILE_PREFIX, MAX_RETAINED_LOG_FILES).unwrap();
        assert_eq!(removed, 3);
        assert!(keep_other.exists());

        for day in 1..=3 {
            assert!(
                !dir.join(format!("quickwrite.log.2026-12-{day:02}"))
                    .exists()
            );
        }
        for day in 4..=8 {
            assert!(
                dir.join(format!("quickwrite.log.2026-12-{day:02}"))
                    .exists()
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn audit_event_debug_contains_only_metadata() {
        let event = AuditEvent {
            operation: Operation::TranslatePtEn,
            provider_id: "ollama".to_owned(),
            model_id: "qwen2.5:3b".to_owned(),
            latency_ms: 1420,
            input_chars: 120,
            output_chars: 115,
            outcome: AuditOutcome::Success,
            error_kind: None,
        };
        let rendered = format!("{event:?}");
        assert!(rendered.contains("TranslatePtEn"));
        assert!(rendered.contains("1420"));
        assert!(rendered.contains("ollama"));
    }
}
