//! GNOME 50 Wayland global shortcut registration, listing, configuration, and event listener
//! via `org.freedesktop.portal.GlobalShortcuts` (`ashpd`).

use std::collections::HashSet;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use ashpd::desktop::global_shortcuts::{
    BindShortcutsOptions, ConfigureShortcutsOptions, GlobalShortcuts, ListShortcutsOptions,
    NewShortcut,
};
use futures_util::StreamExt;
use quickwrite_core::config::{BoundShortcutInfo, ShortcutConfig};
use quickwrite_core::core::{ExecutionMode, ShortcutAction};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use crate::wayland::ensure_host_app_registered;

pub struct ShortcutListenerHandle {
    proxy: Arc<GlobalShortcuts>,
    session: ashpd::desktop::Session<GlobalShortcuts>,
    _task: JoinHandle<()>,
}

impl Drop for ShortcutListenerHandle {
    fn drop(&mut self) {
        self._task.abort();
    }
}

impl ShortcutListenerHandle {
    /// Queries the live bound shortcuts from GNOME via `GlobalShortcuts::ListShortcuts`.
    pub async fn list_bound_shortcuts(&self) -> Result<Vec<BoundShortcutInfo>, String> {
        let listed = self
            .proxy
            .list_shortcuts(&self.session, ListShortcutsOptions::default())
            .await
            .map_err(|err| format!("GlobalShortcuts::list_shortcuts failed: {err}"))?
            .response()
            .map_err(|err| format!("GlobalShortcuts::list_shortcuts response failed: {err}"))?;

        Ok(listed
            .shortcuts()
            .iter()
            .map(|s| BoundShortcutInfo {
                id: s.id().to_owned(),
                description: s.description().to_owned(),
                trigger: s.trigger_description().to_owned(),
            })
            .collect())
    }

    /// Opens GNOME's shortcut configuration UI:
    /// - On `GlobalShortcuts` portal v2+, calls `ConfigureShortcuts` natively.
    /// - On GNOME 50 (portal v1), launches `gnome-control-center keyboard`.
    pub async fn open_configure_ui(&self) -> Result<&'static str, String> {
        if self.proxy.version() >= 2 {
            self.proxy
                .configure_shortcuts(&self.session, None, ConfigureShortcutsOptions::default())
                .await
                .map_err(|err| format!("GlobalShortcuts::configure_shortcuts failed: {err}"))?;
            return Ok("portal_v2");
        }
        launch_gnome_keyboard_settings()?;
        Ok("gnome_settings")
    }
}

pub fn launch_gnome_keyboard_settings() -> Result<(), String> {
    Command::new("gnome-control-center")
        .arg("keyboard")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| {
            format!(
                "Não foi possível abrir Configurações do GNOME (gnome-control-center keyboard): {err}"
            )
        })?;
    Ok(())
}

pub fn build_desired_shortcuts(config: &ShortcutConfig) -> Vec<NewShortcut> {
    ShortcutAction::ALL
        .into_iter()
        .map(|action| {
            let trigger = config.trigger_for(action).trim();
            let shortcut = NewShortcut::new(action.shortcut_id(), action.portal_description());
            if trigger.is_empty() {
                shortcut
            } else {
                shortcut.preferred_trigger(trigger)
            }
        })
        .collect()
}

pub fn has_all_desired_shortcuts<'a>(existing_ids: impl IntoIterator<Item = &'a str>) -> bool {
    let present: HashSet<&'a str> = existing_ids.into_iter().collect();
    ShortcutAction::ALL
        .into_iter()
        .all(|action| present.contains(action.shortcut_id()))
}

pub async fn start_shortcut_listener(
    config: &ShortcutConfig,
    action_tx: UnboundedSender<ShortcutAction>,
) -> Result<ShortcutListenerHandle, String> {
    ensure_host_app_registered().await?;

    let proxy = Arc::new(
        GlobalShortcuts::new()
            .await
            .map_err(|err| format!("failed to connect to GlobalShortcuts portal: {err}"))?,
    );
    let session = proxy
        .create_session(Default::default())
        .await
        .map_err(|err| format!("GlobalShortcuts::create_session failed: {err}"))?;

    let existing = proxy
        .list_shortcuts(&session, ListShortcutsOptions::default())
        .await
        .map_err(|err| format!("GlobalShortcuts::list_shortcuts failed: {err}"))?
        .response()
        .map_err(|err| format!("GlobalShortcuts::list_shortcuts response failed: {err}"))?;

    if has_all_desired_shortcuts(existing.shortcuts().iter().map(|s| s.id())) {
        tracing::info!(
            target: "quickwrite::shortcuts",
            count = existing.shortcuts().len(),
            "reused existing GlobalShortcuts portal bindings"
        );
    } else {
        tracing::info!(
            target: "quickwrite::shortcuts",
            existing_count = existing.shortcuts().len(),
            desired_count = ShortcutAction::ALL.len(),
            "requesting BindShortcuts from xdg-desktop-portal"
        );
        let desired = build_desired_shortcuts(config);
        let bound = proxy
            .bind_shortcuts(&session, &desired, None, BindShortcutsOptions::default())
            .await
            .map_err(|err| format!("GlobalShortcuts::bind_shortcuts failed: {err}"))?
            .response()
            .map_err(|err| format!("GlobalShortcuts::bind_shortcuts response failed: {err}"))?;
        tracing::info!(
            target: "quickwrite::shortcuts",
            bound_count = bound.shortcuts().len(),
            "bound GlobalShortcuts portal shortcuts"
        );
    }

    let mut activated = proxy
        .receive_activated()
        .await
        .map_err(|err| format!("failed to subscribe to Activated signal: {err}"))?;
    let mut deactivated = proxy
        .receive_deactivated()
        .await
        .map_err(|err| format!("failed to subscribe to Deactivated signal: {err}"))?;

    let proxy_bg = Arc::clone(&proxy);
    let task = tokio::spawn(async move {
        let _proxy_guard = proxy_bg;
        while let Some(evt) = activated.next().await {
            let shortcut_id = evt.shortcut_id().to_owned();
            let Some(action) = ShortcutAction::from_shortcut_id(&shortcut_id) else {
                tracing::debug!(
                    target: "quickwrite::shortcuts",
                    shortcut_id = %shortcut_id,
                    "ignoring unrecognized shortcut id"
                );
                continue;
            };

            // For direct GUI selection mode, wait for shortcut key release (`Deactivated`)
            // before injecting Ctrl+C so physical Alt/Super modifiers don't collide with Mutter.
            if action.mode == ExecutionMode::DirectSelection {
                let _ = tokio::time::timeout(Duration::from_millis(600), async {
                    while let Some(deact) = deactivated.next().await {
                        if deact.shortcut_id() == shortcut_id {
                            break;
                        }
                    }
                })
                .await;
            }

            tracing::info!(
                target: "quickwrite::shortcuts",
                shortcut_id = action.shortcut_id(),
                operation = action.operation.as_id(),
                "global shortcut activated"
            );
            if action_tx.send(action).is_err() {
                break;
            }
        }
    });

    Ok(ShortcutListenerHandle {
        proxy,
        session,
        _task: task,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_all_six_shortcuts_and_detects_missing_bindings() {
        let cfg = ShortcutConfig::default();
        let shortcuts = build_desired_shortcuts(&cfg);
        assert_eq!(shortcuts.len(), 6);

        let only_three = ["translate-pt-en", "fix-pt", "improve-prompt"];
        assert!(!has_all_desired_shortcuts(only_three));

        let all_six: Vec<&str> = ShortcutAction::ALL
            .into_iter()
            .map(ShortcutAction::shortcut_id)
            .collect();
        assert!(has_all_desired_shortcuts(all_six));
    }
}
