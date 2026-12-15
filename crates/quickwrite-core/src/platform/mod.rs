//! Platform integration contracts for Ubuntu 26.04 / GNOME 50 Wayland (D-005).
//!
//! Concrete implementations validated in Phase 1 (`poc/wayland-probe`) will be migrated here
//! during Phase 4 (GlobalShortcuts, RemoteDesktop/libei with custom AsyncFd loop, and
//! `org.freedesktop.portal.Clipboard`).

use std::future::Future;
use std::pin::Pin;

use crate::core::Operation;

#[allow(dead_code)]
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureResult {
    Selected(String),
    NoSelection,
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
