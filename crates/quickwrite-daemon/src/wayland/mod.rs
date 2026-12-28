pub mod session;
pub mod shortcuts;

use std::sync::atomic::{AtomicBool, Ordering};

use ashpd::AppID;
use quickwrite_core::config::APP_ID;

static HOST_APP_REGISTERED: AtomicBool = AtomicBool::new(false);

pub fn app_id() -> Result<AppID, String> {
    AppID::try_from(APP_ID).map_err(|err| format!("invalid reverse-DNS AppID '{APP_ID}': {err}"))
}

/// Registers QuickWrite's host identity once per process via `org.freedesktop.host.portal.Registry`.
/// Required for non-Flatpak Wayland apps before opening `GlobalShortcuts` or `RemoteDesktop`.
pub async fn ensure_host_app_registered() -> Result<(), String> {
    if HOST_APP_REGISTERED.load(Ordering::SeqCst) {
        return Ok(());
    }
    let id = app_id()?;
    ashpd::register_host_app(id)
        .await
        .map_err(|err| format!("register_host_app({APP_ID}) failed: {err}"))?;
    HOST_APP_REGISTERED.store(true, Ordering::SeqCst);
    tracing::info!(
        target: "quickwrite::wayland",
        app_id = APP_ID,
        "registered host app identity with xdg-desktop-portal"
    );
    Ok(())
}
