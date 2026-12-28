//! Desktop notifications via `org.freedesktop.Notifications` (`notify-rust`), including
//! interactive `[Restaurar original]` and `[Abrir Configurações]` action callbacks.
//!
//! Privacy invariant: notifications only receive short sanitized status/error summaries,
//! never user input text, AI output text, or API credentials.

use std::sync::mpsc;
use std::time::Duration;

use notify_rust::{Notification, Timeout};
use tokio::sync::mpsc::UnboundedSender;

use crate::tray::DaemonCommand;

pub const ACTION_RESTORE_ORIGINAL: &str = "restore_original";
pub const ACTION_OPEN_SETTINGS: &str = "open_settings";

pub trait Notifier: Send + Sync {
    fn info(&self, summary: &str, body: &str);
    fn error(&self, summary: &str, body: &str);
    fn error_with_open_settings(&self, summary: &str, body: &str);
    fn clipboard_ready_with_restore(&self, summary: &str, body: &str);
}

pub struct DesktopNotifier {
    cmd_tx: UnboundedSender<DaemonCommand>,
}

impl DesktopNotifier {
    pub fn new(cmd_tx: UnboundedSender<DaemonCommand>) -> Self {
        Self { cmd_tx }
    }
}

impl Notifier for DesktopNotifier {
    fn info(&self, summary: &str, body: &str) {
        let summary = summary.to_owned();
        let body = body.to_owned();
        tokio::task::spawn_blocking(move || {
            if let Err(err) = Notification::new()
                .appname("QuickWrite")
                .summary(&summary)
                .body(&body)
                .timeout(Timeout::Milliseconds(4_000))
                .show()
            {
                tracing::warn!(
                    target: "quickwrite::notify",
                    error = %err,
                    "failed to show info notification"
                );
            }
        });
    }

    fn error(&self, summary: &str, body: &str) {
        let summary = summary.to_owned();
        let body = body.to_owned();
        tokio::task::spawn_blocking(move || {
            if let Err(err) = Notification::new()
                .appname("QuickWrite")
                .summary(&summary)
                .body(&body)
                .timeout(Timeout::Milliseconds(6_000))
                .show()
            {
                tracing::warn!(
                    target: "quickwrite::notify",
                    error = %err,
                    "failed to show error notification"
                );
            }
        });
    }

    fn error_with_open_settings(&self, summary: &str, body: &str) {
        let summary = summary.to_owned();
        let body = body.to_owned();
        let cmd_tx = self.cmd_tx.clone();
        tokio::task::spawn_blocking(move || {
            let handle = match Notification::new()
                .appname("QuickWrite")
                .summary(&summary)
                .body(&body)
                .action(ACTION_OPEN_SETTINGS, "Abrir Configurações")
                .timeout(Timeout::Milliseconds(10_000))
                .show()
            {
                Ok(h) => h,
                Err(err) => {
                    tracing::warn!(
                        target: "quickwrite::notify",
                        error = %err,
                        "failed to show actionable settings error notification"
                    );
                    return;
                }
            };

            let (tx, rx) = mpsc::channel::<String>();
            std::thread::spawn(move || {
                handle.wait_for_action(|action_id| {
                    let _ = tx.send(action_id.to_owned());
                });
            });

            if let Ok(action_id) = rx.recv_timeout(Duration::from_secs(30))
                && action_id == ACTION_OPEN_SETTINGS
            {
                tracing::info!(
                    target: "quickwrite::notify",
                    "user clicked [Abrir Configurações] notification action"
                );
                let _ = cmd_tx.send(DaemonCommand::OpenSettings {
                    activation_token: None,
                });
            }
        });
    }

    fn clipboard_ready_with_restore(&self, summary: &str, body: &str) {
        let summary = summary.to_owned();
        let body = body.to_owned();
        let cmd_tx = self.cmd_tx.clone();
        tokio::task::spawn_blocking(move || {
            let handle = match Notification::new()
                .appname("QuickWrite")
                .summary(&summary)
                .body(&body)
                .action(ACTION_RESTORE_ORIGINAL, "Restaurar original")
                .timeout(Timeout::Milliseconds(12_000))
                .show()
            {
                Ok(h) => h,
                Err(err) => {
                    tracing::warn!(
                        target: "quickwrite::notify",
                        error = %err,
                        "failed to show interactive clipboard-ready notification"
                    );
                    return;
                }
            };

            let (tx, rx) = mpsc::channel::<String>();
            std::thread::spawn(move || {
                handle.wait_for_action(|action_id| {
                    let _ = tx.send(action_id.to_owned());
                });
            });

            if let Ok(action_id) = rx.recv_timeout(Duration::from_secs(30))
                && action_id == ACTION_RESTORE_ORIGINAL
            {
                tracing::info!(
                    target: "quickwrite::notify",
                    "user clicked [Restaurar original] notification action"
                );
                let _ = cmd_tx.send(DaemonCommand::RestoreLastOriginal);
            }
        });
    }
}
