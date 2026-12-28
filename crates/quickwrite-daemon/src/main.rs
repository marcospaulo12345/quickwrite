mod ipc;
mod launcher;
mod notify;
mod orchestrator;
mod tray;
mod wayland;

use std::fs;
use std::process::ExitCode;
use std::sync::Arc;

use ksni::TrayMethods;
use quickwrite_core::config::{
    IPC_CMD_CONFIG_UPDATED, IPC_CMD_CONFIGURE_SHORTCUTS, IPC_CMD_GET_BOUND_SHORTCUTS,
    IPC_CMD_OPEN_SETTINGS, default_config_path, default_restore_token_path, encode_bound_shortcuts,
    load_or_create_at,
};
use quickwrite_core::core::{AppStatus, ShortcutAction};
use quickwrite_core::logging::{default_log_dir, init_logging};
use quickwrite_core::secrets::{Oo7SecretStore, PROVIDER_API_KEY_NAME, SecretStore};
use tokio::sync::{mpsc, oneshot};

use crate::ipc::{
    bind_daemon_socket, default_socket_path, read_command_stream, try_notify_running_daemon,
    write_reply,
};
use crate::notify::{DesktopNotifier, Notifier};
use crate::orchestrator::{
    DesktopSession, LiveProviderFactory, Orchestrator, ProviderFactory, StatusSink,
};
use crate::tray::{DaemonCommand, QuickWriteTray};
use crate::wayland::session::WaylandDesktopSession;
use crate::wayland::shortcuts::{launch_gnome_keyboard_settings, start_shortcut_listener};

struct TrayStatusSink {
    handle: Option<ksni::Handle<QuickWriteTray>>,
}

impl StatusSink for TrayStatusSink {
    fn update_ui_state(
        &self,
        status: AppStatus,
        is_busy: bool,
        has_last_original: bool,
        detail: Option<String>,
    ) {
        if let Some(handle) = self.handle.clone() {
            tokio::spawn(async move {
                let _ = handle
                    .update(move |tray| {
                        tray.set_ui_state(status, is_busy, has_last_original, detail);
                    })
                    .await;
            });
        }
    }
}

struct IpcRequest {
    command: String,
    reply_tx: oneshot::Sender<String>,
}

async fn compute_idle_status(
    config_path: &std::path::Path,
    secret_store: &dyn SecretStore,
) -> (AppStatus, Option<String>) {
    let loaded = load_or_create_at(config_path);
    if loaded.warning.is_some() {
        return (
            AppStatus::ConfigWarning,
            Some("config.toml inválido (mantido intacto)".to_owned()),
        );
    }
    if !loaded.config.provider.is_ready_for_requests() {
        return (
            AppStatus::NotConfigured,
            Some("Confirme privacidade em Configurações".to_owned()),
        );
    }
    match secret_store.get_secret(PROVIDER_API_KEY_NAME).await {
        Ok(Some(v)) if !v.trim().is_empty() => (AppStatus::Ready, None),
        Ok(_) => (
            AppStatus::NotConfigured,
            Some("Cadastre sua chave de API em Configurações".to_owned()),
        ),
        Err(_) => (AppStatus::Ready, None),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let socket_path = default_socket_path();

    // Fast single-instance handoff: if the daemon is already running, ask it to open Settings
    // and exit immediately without initializing logging or spawning a second tray.
    match try_notify_running_daemon(&socket_path).await {
        Ok(true) => return ExitCode::SUCCESS,
        Ok(false) => {}
        Err(err) => {
            eprintln!("[quickwrite] warning checking existing instance: {err}");
        }
    }

    let log_dir = default_log_dir();
    let _logging_guard = match init_logging(log_dir) {
        Ok(guard) => Some(guard),
        Err(err) => {
            eprintln!("[quickwrite] failed to initialize file logging: {err}");
            None
        }
    };

    let config_path = default_config_path();
    let loaded_config = load_or_create_at(&config_path);
    let secret_store: Arc<dyn SecretStore> = Arc::new(Oo7SecretStore::new());
    let (initial_status, initial_detail) =
        compute_idle_status(&config_path, secret_store.as_ref()).await;

    if loaded_config.warning.is_some() {
        tracing::warn!(
            target: "quickwrite::config",
            path = %loaded_config.path.display(),
            "loaded fallback defaults due to invalid config file"
        );
    } else {
        tracing::info!(
            target: "quickwrite::config",
            path = %loaded_config.path.display(),
            created_default = loaded_config.created_default,
            "configuration loaded"
        );
    }

    let listener = match bind_daemon_socket(&socket_path) {
        Ok(l) => l,
        Err(err) => {
            tracing::error!(
                target: "quickwrite::lifecycle",
                path = %socket_path.display(),
                error = %err,
                "failed to bind single-instance socket"
            );
            return ExitCode::FAILURE;
        }
    };

    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<DaemonCommand>();

    let mut tray = QuickWriteTray::new(initial_status, cmd_tx.clone());
    tray.set_ui_state(initial_status, false, false, initial_detail.clone());
    let tray_handle = match tray.spawn().await {
        Ok(handle) => Some(handle),
        Err(err) => {
            tracing::warn!(
                target: "quickwrite::tray",
                error = %err,
                "failed to register StatusNotifierItem tray; single-instance socket still active"
            );
            None
        }
    };

    let notifier: Arc<dyn Notifier> = Arc::new(DesktopNotifier::new(cmd_tx.clone()));
    let status_sink: Arc<dyn StatusSink> = Arc::new(TrayStatusSink {
        handle: tray_handle.clone(),
    });

    let wayland_session = Arc::new(WaylandDesktopSession::new(default_restore_token_path()));

    // Forward GlobalShortcuts portal activations straight into the event loop.
    let (shortcut_tx, mut shortcut_rx) = mpsc::unbounded_channel::<ShortcutAction>();
    let mut shortcut_handle = match start_shortcut_listener(
        &loaded_config.config.shortcuts,
        shortcut_tx.clone(),
    )
    .await
    {
        Ok(h) => Some(h),
        Err(err) => {
            tracing::error!(
                target: "quickwrite::shortcuts",
                error = %err,
                "failed to initialize GlobalShortcuts portal"
            );
            status_sink.update_ui_state(
                AppStatus::Error,
                false,
                false,
                Some("GlobalShortcuts indisponível".to_owned()),
            );
            notifier.error(
                    "QuickWrite: Atalhos indisponíveis",
                    "Não foi possível registrar atalhos no GNOME (verifique o arquivo .desktop e tente 'Reconectar Portais').",
                );
            None
        }
    };

    // Connect RemoteDesktop + PortalClipboard immediately on startup (clean onboarding and
    // immediate clipboard MIME tracking), with automatic reconnect via restore_token if dropped.
    if let Err(err) = wayland_session.connect_or_reconnect().await {
        tracing::error!(
            target: "quickwrite::wayland",
            error = %err,
            "failed to start RemoteDesktop + Clipboard portal session at startup"
        );
        status_sink.update_ui_state(
            AppStatus::Error,
            false,
            false,
            Some("Portal Wayland pendente".to_owned()),
        );
        notifier.error(
            "QuickWrite: Portal Wayland pendente",
            "Permissão de teclado/clipboard não concedida. Clique em 'Reconectar Portais' no ícone da barra superior.",
        );
    }

    let provider_factory: Arc<dyn ProviderFactory> =
        Arc::new(LiveProviderFactory::new(Arc::clone(&secret_store)));

    let orchestrator = Arc::new(Orchestrator::new(
        config_path.clone(),
        Arc::clone(&wayland_session) as Arc<dyn DesktopSession>,
        provider_factory,
        Arc::clone(&notifier),
        Arc::clone(&status_sink),
    ));

    tracing::info!(
        target: "quickwrite::lifecycle",
        pid = std::process::id(),
        socket = %socket_path.display(),
        shortcuts_ready = shortcut_handle.is_some(),
        "quickwrite pure-Rust daemon started (0 WebKitGTK memory)"
    );

    // Accept secondary-instance and Settings UI IPC requests over the `0600` Unix socket.
    let (ipc_req_tx, mut ipc_req_rx) = mpsc::unbounded_channel::<IpcRequest>();
    let ipc_task = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let req_tx = ipc_req_tx.clone();
                    tokio::spawn(async move {
                        if let Ok((Some(command), stream)) = read_command_stream(stream).await {
                            let (reply_tx, reply_rx) = oneshot::channel();
                            if req_tx.send(IpcRequest { command, reply_tx }).is_ok()
                                && let Ok(reply) = reply_rx.await
                            {
                                let _ = write_reply(stream, &reply).await;
                            }
                        }
                    });
                }
                Err(err) => {
                    tracing::warn!(
                        target: "quickwrite::lifecycle",
                        error = %err,
                        "Unix socket accept error"
                    );
                }
            }
        }
    });

    #[cfg(unix)]
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("failed to register SIGTERM handler");

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                tracing::info!(target: "quickwrite::lifecycle", "SIGINT received; shutting down daemon");
                break;
            }
            _ = sigterm.recv() => {
                tracing::info!(target: "quickwrite::lifecycle", "SIGTERM received; shutting down daemon");
                break;
            }
            Some(action) = shortcut_rx.recv() => {
                let orch = Arc::clone(&orchestrator);
                tokio::spawn(async move {
                    orch.execute_action(action).await;
                });
            }
            Some(ipc_req) = ipc_req_rx.recv() => {
                match ipc_req.command.as_str() {
                    IPC_CMD_OPEN_SETTINGS => {
                        tracing::info!(
                            target: "quickwrite::lifecycle",
                            "second instance detected via Unix socket; opening settings UI"
                        );
                        launcher::spawn_settings_ui(None);
                        let _ = ipc_req.reply_tx.send("OK".to_owned());
                    }
                    IPC_CMD_CONFIG_UPDATED => {
                        let (status, detail) =
                            compute_idle_status(&config_path, secret_store.as_ref()).await;
                        status_sink.update_ui_state(
                            status,
                            false,
                            orchestrator.has_last_original(),
                            detail,
                        );
                        tracing::info!(
                            target: "quickwrite::config",
                            ?status,
                            "synchronized daemon status after Settings UI update"
                        );
                        let _ = ipc_req.reply_tx.send("OK".to_owned());
                    }
                    IPC_CMD_GET_BOUND_SHORTCUTS => {
                        let reply = if let Some(ref handle) = shortcut_handle {
                            match handle.list_bound_shortcuts().await {
                                Ok(list) => encode_bound_shortcuts(&list),
                                Err(err) => {
                                    tracing::warn!(
                                        target: "quickwrite::shortcuts",
                                        error = %err,
                                        "failed listing bound shortcuts for Settings UI"
                                    );
                                    "[]".to_owned()
                                }
                            }
                        } else {
                            "[]".to_owned()
                        };
                        let _ = ipc_req.reply_tx.send(reply);
                    }
                    IPC_CMD_CONFIGURE_SHORTCUTS => {
                        let result = if let Some(ref handle) = shortcut_handle {
                            handle.open_configure_ui().await
                        } else {
                            launch_gnome_keyboard_settings().map(|()| "gnome_settings")
                        };
                        let reply = match result {
                            Ok(mode) => format!("OK:{mode}"),
                            Err(err) => format!("ERR:{err}"),
                        };
                        let _ = ipc_req.reply_tx.send(reply);
                    }
                    other => {
                        tracing::debug!(
                            target: "quickwrite::lifecycle",
                            command = %other,
                            "ignoring unknown Unix socket command"
                        );
                        let _ = ipc_req.reply_tx.send("ERR:unknown_command".to_owned());
                    }
                }
            }
            Some(cmd) = cmd_rx.recv() => {
                match cmd {
                    DaemonCommand::TriggerAction(action) => {
                        let orch = Arc::clone(&orchestrator);
                        tokio::spawn(async move {
                            orch.execute_action(action).await;
                        });
                    }
                    DaemonCommand::CancelActive => {
                        orchestrator.cancel_active();
                    }
                    DaemonCommand::RestoreLastOriginal => {
                        let orch = Arc::clone(&orchestrator);
                        tokio::spawn(async move {
                            orch.restore_last_original().await;
                        });
                    }
                    DaemonCommand::ReconnectPortals => {
                        let fresh_cfg = load_or_create_at(&config_path);
                        let mut all_ok = true;
                        match start_shortcut_listener(&fresh_cfg.config.shortcuts, shortcut_tx.clone()).await {
                            Ok(h) => shortcut_handle = Some(h),
                            Err(err) => {
                                all_ok = false;
                                tracing::error!(
                                    target: "quickwrite::shortcuts",
                                    error = %err,
                                    "failed to reconnect GlobalShortcuts portal"
                                );
                            }
                        }
                        if let Err(err) = wayland_session.connect_or_reconnect().await {
                            all_ok = false;
                            tracing::error!(
                                target: "quickwrite::wayland",
                                error = %err,
                                "failed to reconnect RemoteDesktop + Clipboard portal"
                            );
                        }
                        let (new_status, new_detail) = if !all_ok {
                            notifier.error(
                                "QuickWrite: Reconexão falhou",
                                "Não foi possível reconectar os Portais Wayland.",
                            );
                            (
                                AppStatus::Error,
                                Some("Falha ao reconectar Portais".to_owned()),
                            )
                        } else {
                            let (idle_status, idle_detail) =
                                compute_idle_status(&config_path, secret_store.as_ref()).await;
                            notifier.info("QuickWrite", "Portais Wayland reconectados.");
                            (idle_status, idle_detail)
                        };
                        status_sink.update_ui_state(
                            new_status,
                            false,
                            orchestrator.has_last_original(),
                            new_detail,
                        );
                    }
                    DaemonCommand::OpenSettings { activation_token } => {
                        launcher::spawn_settings_ui(activation_token);
                    }
                    DaemonCommand::Quit => {
                        tracing::info!(target: "quickwrite::lifecycle", "quit requested from tray");
                        break;
                    }
                }
            }
        }
    }

    drop(shortcut_handle);
    ipc_task.abort();
    if let Some(handle) = tray_handle {
        handle.shutdown().await;
    }
    let _ = fs::remove_file(&socket_path);
    ExitCode::SUCCESS
}
