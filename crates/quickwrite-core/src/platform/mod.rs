//! Platform integration contracts for Ubuntu 26.04 / GNOME 50 Wayland (D-005).
//!
//! Concrete Wayland portal implementations (`GlobalShortcuts`, `RemoteDesktop`/`libei`, and
//! `org.freedesktop.portal.Clipboard`) live in `quickwrite-daemon`, keeping `quickwrite-core`
//! free of desktop-session dependencies.

use std::future::Future;
use std::pin::Pin;

use crate::core::Operation;

#[allow(dead_code)]
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Conservative clipboard snapshot taken before direct selection replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardSnapshot {
    Empty,
    Text(String),
    NonText(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureResult {
    Selected(String),
    NoSelection,
}

/// Outcome of pasting transformed text via `Ctrl+V` + `PortalClipboard::SelectionTransfer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteOutcome {
    /// Target window read the selection via `SelectionTransfer` within the confirmation window.
    ConfirmedByTarget,
    /// Target window did not read our selection (focus lost or non-editable target).
    /// Caller MUST keep the transformed text in the clipboard and notify the user.
    UnconfirmedTimeout,
}

pub fn has_plain_text_mime(mime_types: &[String]) -> bool {
    mime_types.iter().any(|m| {
        m.eq_ignore_ascii_case("text/plain;charset=utf-8")
            || m.eq_ignore_ascii_case("text/plain")
            || m.eq_ignore_ascii_case("UTF8_STRING")
            || m.eq_ignore_ascii_case("STRING")
    })
}

#[allow(dead_code)]
pub trait ShortcutBackend: Send + Sync {
    fn register_shortcuts(&self) -> BoxFuture<'_, Result<(), String>>;
}

#[allow(dead_code)]
pub trait InputBackend: Send + Sync {
    fn send_copy(&self) -> BoxFuture<'_, Result<(), String>>;
    fn send_paste(&self) -> BoxFuture<'_, Result<(), String>>;
}

#[allow(dead_code)]
pub trait ClipboardBackend: Send + Sync {
    fn read_text(&self) -> BoxFuture<'_, Result<Option<String>, String>>;
    fn write_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn capture_selection(
        &self,
        operation: Operation,
    ) -> BoxFuture<'_, Result<CaptureResult, String>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_plain_text_mime_variants() {
        assert!(has_plain_text_mime(&[
            "text/html".to_owned(),
            "text/plain;charset=utf-8".to_owned()
        ]));
        assert!(has_plain_text_mime(&["UTF8_STRING".to_owned()]));
        assert!(!has_plain_text_mime(&["image/png".to_owned()]));
        assert!(!has_plain_text_mime(&[]));
    }
}
