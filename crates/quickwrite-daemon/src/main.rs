mod ipc;
mod launcher;
mod tray;

use std::fs;
use std::process::ExitCode;

use ksni::TrayMethods;
use quickwrite_core::config::{default_config_path, load_or_create_at};
use quickwrite_core::core::AppStatus;
use quickwrite_core::logging::{default_log_dir, init_logging};
use tokio::sync::mpsc;

use crate::ipc::{
    CMD_OPEN_SETTINGS, bind_daemon_socket, default_socket_path, read_command,
    try_notify_running_daemon,
};
use crate::tray::{DaemonCommand, QuickWriteTray};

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
    let initial_status = if loaded_config.warning.is_some() {
        tracing::warn!(
            target: "quickwrite::config",
            path = %loaded_config.path.display(),
            "loaded fallback defaults due to invalid config file"
        );
        AppStatus::ConfigWarning
    } else if !loaded_config.config.provider.is_ready_for_requests() {
        tracing::info!(
            target: "quickwrite::config",
            path = %loaded_config.path.display(),
            created_default = loaded_config.created_default,
            "configuration loaded (provider not yet acknowledged/configured)"
        );
        AppStatus::NotConfigured
    } else {
        tracing::info!(
            target: "quickwrite::config",
            path = %loaded_config.path.display(),
            created_default = loaded_config.created_default,
            "configuration loaded"
        );
        AppStatus::Ready
    };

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

    let tray = QuickWriteTray::new(initial_status, cmd_tx.clone());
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

    tracing::info!(
        target: "quickwrite::lifecycle",
        pid = std::process::id(),
        socket = %socket_path.display(),
        "quickwrite pure-Rust daemon started silently (0 WebKitGTK memory)"
    );

    // Accept secondary-instance requests over Unix socket.
    let ipc_tx = cmd_tx.clone();
    let ipc_task = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    if let Ok(Some(cmd)) = read_command(stream).await
                        && cmd == CMD_OPEN_SETTINGS
                    {
                        tracing::info!(
                            target: "quickwrite::lifecycle",
                            "second instance detected via Unix socket; opening settings UI"
                        );
                        let _ = ipc_tx.send(DaemonCommand::OpenSettings {
                            activation_token: None,
                        });
                    }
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
            Some(cmd) = cmd_rx.recv() => {
                match cmd {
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

    ipc_task.abort();
    if let Some(handle) = tray_handle {
        handle.shutdown().await;
    }
    let _ = fs::remove_file(&socket_path);
    ExitCode::SUCCESS
}
