use anyhow::{Context, Result};
use ashpd::AppID;
use ashpd::desktop::global_shortcuts::{
    BindShortcutsOptions, GlobalShortcuts, ListShortcutsOptions, NewShortcut,
};
use futures_util::StreamExt;

pub const APP_ID: &str = "io.github.marcospaulo12345.QuickWrite";

pub struct ShortcutSession {
    pub proxy: GlobalShortcuts,
    pub _session: ashpd::desktop::Session<GlobalShortcuts>,
}

pub fn app_id() -> Result<AppID> {
    AppID::try_from(APP_ID).context("invalid reverse-DNS AppID")
}

pub async fn register_host_identity() -> Result<()> {
    let id = app_id()?;
    match ashpd::register_host_app(id).await {
        Ok(()) => {
            println!("[portal] registered host app identity: {APP_ID}");
            Ok(())
        }
        Err(err) => {
            // If another portal call in the same process already registered it, warn clearly.
            println!(
                "[portal] register_host_app returned error (may be fatal if not already registered): {err}"
            );
            Err(err.into())
        }
    }
}

pub fn default_shortcuts() -> Vec<NewShortcut> {
    vec![
        NewShortcut::new("translate-pt-en", "QuickWrite: Traduzir PT -> EN")
            .preferred_trigger("<Super><Alt>t"),
        NewShortcut::new("fix-pt", "QuickWrite: Corrigir Portugues")
            .preferred_trigger("<Super><Alt>c"),
        NewShortcut::new("improve-prompt", "QuickWrite: Melhorar Prompt")
            .preferred_trigger("<Super><Alt>p"),
    ]
}

pub async fn open_and_bind(already_registered: bool) -> Result<ShortcutSession> {
    if !already_registered {
        register_host_identity().await?;
    }

    let proxy = GlobalShortcuts::new()
        .await
        .context("failed to connect to org.freedesktop.portal.GlobalShortcuts")?;
    println!("[shortcuts] portal interface version: {}", proxy.version());

    let session = proxy
        .create_session(Default::default())
        .await
        .context("GlobalShortcuts::create_session failed")?;
    println!("[shortcuts] session created");

    let existing = proxy
        .list_shortcuts(&session, ListShortcutsOptions::default())
        .await
        .context("GlobalShortcuts::list_shortcuts failed")?
        .response()
        .context("GlobalShortcuts::list_shortcuts response failed")?;

    if existing.shortcuts().len() >= 3 {
        println!(
            "[shortcuts] found {} existing shortcuts:",
            existing.shortcuts().len()
        );
        for s in existing.shortcuts() {
            println!(
                "  - id={} | trigger={} | desc={}",
                s.id(),
                s.trigger_description(),
                s.description()
            );
        }
    } else {
        println!("[shortcuts] requesting BindShortcuts dialog from GNOME...");
        let desired = default_shortcuts();
        let bound = proxy
            .bind_shortcuts(&session, &desired, None, BindShortcutsOptions::default())
            .await
            .context("GlobalShortcuts::bind_shortcuts failed")?
            .response()
            .context("GlobalShortcuts::bind_shortcuts response failed")?;

        println!("[shortcuts] bound {} shortcuts:", bound.shortcuts().len());
        for s in bound.shortcuts() {
            println!(
                "  - id={} | trigger={} | desc={}",
                s.id(),
                s.trigger_description(),
                s.description()
            );
        }
    }

    Ok(ShortcutSession {
        proxy,
        _session: session,
    })
}

pub async fn run_probe() -> Result<()> {
    let state = open_and_bind(false).await?;

    let mut activated = state
        .proxy
        .receive_activated()
        .await
        .context("failed to subscribe to Activated signal")?;
    let mut changed = state
        .proxy
        .receive_shortcuts_changed()
        .await
        .context("failed to subscribe to ShortcutsChanged signal")?;

    println!("[shortcuts] listening for global shortcut activations (press Ctrl+C to stop)...");

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                println!("[shortcuts] Ctrl+C received, exiting.");
                break;
            }
            Some(evt) = activated.next() => {
                println!(
                    "[shortcuts] ACTIVATED id={} timestamp_ms={}",
                    evt.shortcut_id(),
                    evt.timestamp().as_millis()
                );
            }
            Some(evt) = changed.next() => {
                println!("[shortcuts] SHORTCUTS_CHANGED ({} shortcuts):", evt.shortcuts().len());
                for s in evt.shortcuts() {
                    println!("  - id={} | trigger={}", s.id(), s.trigger_description());
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_app_id_is_valid_reverse_dns() {
        let id = app_id().expect("APP_ID must be valid");
        assert_eq!(id.to_string(), "io.github.marcospaulo12345.QuickWrite");
    }

    #[test]
    fn defines_three_mvp_shortcuts() {
        let shortcuts = default_shortcuts();
        assert_eq!(shortcuts.len(), 3);
    }
}
