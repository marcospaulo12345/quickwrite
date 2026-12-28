use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use quickwrite_core::config::autostart::{
    default_autostart_path, is_autostart_enabled_at, resolve_daemon_binary, set_autostart_at,
};
use quickwrite_core::config::{
    APP_ID, AppConfig, BoundShortcutInfo, IPC_CMD_CONFIG_UPDATED, IPC_CMD_CONFIGURE_SHORTCUTS,
    IPC_CMD_GET_BOUND_SHORTCUTS, ProviderConfig, decode_bound_shortcuts, default_config_path,
    default_daemon_socket_path, default_restore_token_path, load_or_create_at, save_at,
};
use quickwrite_core::core::{AppStatus, Operation};
use quickwrite_core::logging::{
    AuditEvent, AuditOutcome, LoggingGuard, default_log_dir, init_logging, log_audit_event,
};
use quickwrite_core::providers::{
    ConnectionTestResult, fetch_available_models, test_provider_connection,
};
use quickwrite_core::secrets::{Oo7SecretStore, PROVIDER_API_KEY_NAME, SecretStore};
use serde::Serialize;
use tauri::{Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::Command;

const SETTINGS_WINDOW_LABEL: &str = "settings";
const KEYRING_PROBE_SECRET_KEY: &str = "__quickwrite_phase2_probe__";

pub struct SettingsAppState {
    pub config_path: PathBuf,
    pub autostart_path: PathBuf,
    pub socket_path: PathBuf,
    pub secret_store: Arc<dyn SecretStore>,
    pub log_dir: PathBuf,
    pub restore_token_path: PathBuf,
    pub _logging_guard: Option<LoggingGuard>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsStatePayload {
    pub app_id: String,
    pub version: String,
    pub pid: u32,
    pub status_label: String,
    pub config_path: String,
    pub config_created_default: bool,
    pub config_warning: Option<String>,
    pub log_dir: String,
    pub restore_token_path: String,
    pub autostart_path: String,
    pub autostart_enabled: bool,
    pub has_api_key: bool,
    pub daemon_running: bool,
    pub bound_shortcuts: Vec<BoundShortcutInfo>,
    pub config: AppConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSettingsResult {
    pub status_label: String,
    pub daemon_notified: bool,
    pub autostart_enabled: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyStatusResult {
    pub has_api_key: bool,
    pub daemon_notified: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticResult {
    pub ok: bool,
    pub message: String,
}

async fn send_daemon_ipc(socket_path: &std::path::Path, command: &str) -> Option<String> {
    let fut = async {
        let mut stream = UnixStream::connect(socket_path).await.ok()?;
        stream
            .write_all(format!("{command}\n").as_bytes())
            .await
            .ok()?;
        stream.flush().await.ok()?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        let n = reader.read_line(&mut line).await.ok()?;
        if n == 0 {
            None
        } else {
            Some(line.trim().to_owned())
        }
    };
    tokio::time::timeout(Duration::from_millis(1_500), fut)
        .await
        .ok()
        .flatten()
}

fn compute_status_label(warning: Option<&str>, config: &AppConfig, has_api_key: bool) -> String {
    let status = if warning.is_some() {
        AppStatus::ConfigWarning
    } else if !config.provider.is_ready_for_requests() || !has_api_key {
        AppStatus::NotConfigured
    } else {
        AppStatus::Ready
    };
    status.tray_label().to_owned()
}

async fn resolve_api_key(
    secret_store: &dyn SecretStore,
    override_key: Option<String>,
) -> Result<String, String> {
    if let Some(raw) = override_key {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }
    secret_store
        .get_secret(PROVIDER_API_KEY_NAME)
        .await
        .map_err(|err| format!("Falha ao consultar GNOME Keyring: {err}"))?
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "Nenhuma chave de API cadastrada. Informe uma chave ou salve-a no GNOME Keyring."
                .to_owned()
        })
}

#[tauri::command]
async fn get_settings_state(
    state: State<'_, SettingsAppState>,
) -> Result<SettingsStatePayload, String> {
    let mut loaded = load_or_create_at(&state.config_path);
    let autostart_enabled = is_autostart_enabled_at(&state.autostart_path);
    loaded.config.behavior.autostart = autostart_enabled;

    let has_api_key = state
        .secret_store
        .get_secret(PROVIDER_API_KEY_NAME)
        .await
        .ok()
        .flatten()
        .is_some_and(|v| !v.trim().is_empty());

    let (daemon_running, bound_shortcuts) =
        match send_daemon_ipc(&state.socket_path, IPC_CMD_GET_BOUND_SHORTCUTS).await {
            Some(raw_json) => (true, decode_bound_shortcuts(&raw_json)),
            None => (false, Vec::new()),
        };

    let status_label = compute_status_label(loaded.warning.as_deref(), &loaded.config, has_api_key);

    Ok(SettingsStatePayload {
        app_id: APP_ID.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        pid: std::process::id(),
        status_label,
        config_path: loaded.path.display().to_string(),
        config_created_default: loaded.created_default,
        config_warning: loaded.warning,
        log_dir: state.log_dir.display().to_string(),
        restore_token_path: state.restore_token_path.display().to_string(),
        autostart_path: state.autostart_path.display().to_string(),
        autostart_enabled,
        has_api_key,
        daemon_running,
        bound_shortcuts,
        config: loaded.config,
    })
}

#[tauri::command]
async fn save_settings(
    config: AppConfig,
    state: State<'_, SettingsAppState>,
) -> Result<SaveSettingsResult, String> {
    save_at(&state.config_path, &config).map_err(|err| format!("Configuração inválida: {err}"))?;

    let current_exe = std::env::current_exe().ok();
    let daemon_exec = resolve_daemon_binary(current_exe.as_deref());
    set_autostart_at(
        &state.autostart_path,
        config.behavior.autostart,
        &daemon_exec,
    )
    .map_err(|err| format!("Configuração salva, mas falhou ao atualizar autostart XDG: {err}"))?;

    let autostart_enabled = is_autostart_enabled_at(&state.autostart_path);
    let has_api_key = state
        .secret_store
        .get_secret(PROVIDER_API_KEY_NAME)
        .await
        .ok()
        .flatten()
        .is_some_and(|v| !v.trim().is_empty());

    let daemon_notified = send_daemon_ipc(&state.socket_path, IPC_CMD_CONFIG_UPDATED)
        .await
        .is_some();

    tracing::info!(
        target: "quickwrite::config",
        daemon_notified,
        autostart_enabled,
        privacy_acknowledged = config.provider.privacy_acknowledged,
        "settings saved via Settings UI"
    );

    let message = if daemon_notified {
        "Configurações salvas e aplicadas imediatamente ao daemon.".to_owned()
    } else {
        "Configurações salvas. O daemon não está em execução — as mudanças valerão ao iniciar o QuickWrite.".to_owned()
    };

    Ok(SaveSettingsResult {
        status_label: compute_status_label(None, &config, has_api_key),
        daemon_notified,
        autostart_enabled,
        message,
    })
}

#[tauri::command]
async fn save_api_key(
    api_key: String,
    state: State<'_, SettingsAppState>,
) -> Result<ApiKeyStatusResult, String> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return Err("A chave de API não pode estar vazia.".to_owned());
    }

    state
        .secret_store
        .set_secret(PROVIDER_API_KEY_NAME, trimmed)
        .await
        .map_err(|err| format!("Falha ao gravar chave no GNOME Keyring: {err}"))?;

    let daemon_notified = send_daemon_ipc(&state.socket_path, IPC_CMD_CONFIG_UPDATED)
        .await
        .is_some();

    tracing::info!(
        target: "quickwrite::secrets",
        outcome = "saved",
        daemon_notified,
        "provider API key stored in GNOME Keyring"
    );

    Ok(ApiKeyStatusResult {
        has_api_key: true,
        daemon_notified,
        message: "Chave de API salva com segurança no GNOME Keyring.".to_owned(),
    })
}

#[tauri::command]
async fn delete_api_key(state: State<'_, SettingsAppState>) -> Result<ApiKeyStatusResult, String> {
    state
        .secret_store
        .delete_secret(PROVIDER_API_KEY_NAME)
        .await
        .map_err(|err| format!("Falha ao remover chave do GNOME Keyring: {err}"))?;

    let daemon_notified = send_daemon_ipc(&state.socket_path, IPC_CMD_CONFIG_UPDATED)
        .await
        .is_some();

    tracing::info!(
        target: "quickwrite::secrets",
        outcome = "deleted",
        daemon_notified,
        "provider API key removed from GNOME Keyring"
    );

    Ok(ApiKeyStatusResult {
        has_api_key: false,
        daemon_notified,
        message: "Chave de API removida do GNOME Keyring.".to_owned(),
    })
}

#[tauri::command]
async fn fetch_provider_models(
    base_url: String,
    api_key_override: Option<String>,
    timeout_ms: u64,
    state: State<'_, SettingsAppState>,
) -> Result<Vec<String>, String> {
    let key = resolve_api_key(state.secret_store.as_ref(), api_key_override).await?;
    let clamped_timeout = timeout_ms.clamp(2_000, 30_000);
    fetch_available_models(&base_url, &key, clamped_timeout)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn test_connection(
    provider: ProviderConfig,
    api_key_override: Option<String>,
    timeout_ms: u64,
    state: State<'_, SettingsAppState>,
) -> Result<ConnectionTestResult, String> {
    let key = resolve_api_key(state.secret_store.as_ref(), api_key_override).await?;
    let clamped_timeout = timeout_ms.clamp(2_000, 60_000);
    let result = test_provider_connection(provider, &key, clamped_timeout)
        .await
        .map_err(|err| err.to_string())?;

    tracing::info!(
        target: "quickwrite::providers",
        model = %result.model_id,
        latency_ms = result.latency_ms,
        sample_ok = result.sample_ok,
        "provider connection test succeeded"
    );

    Ok(result)
}

#[tauri::command]
async fn open_gnome_shortcuts(
    state: State<'_, SettingsAppState>,
) -> Result<DiagnosticResult, String> {
    if let Some(reply) = send_daemon_ipc(&state.socket_path, IPC_CMD_CONFIGURE_SHORTCUTS).await {
        if reply == "OK:portal_v2" {
            return Ok(DiagnosticResult {
                ok: true,
                message: "Janela de atalhos do portal XDG aberta.".to_owned(),
            });
        }
        if reply == "OK:gnome_settings" {
            return Ok(DiagnosticResult {
                ok: true,
                message: "Configurações de Teclado do GNOME abertas (vá em Ver e personalizar atalhos → Aplicativos / QuickWrite).".to_owned(),
            });
        }
        if let Some(err) = reply.strip_prefix("ERR:") {
            return Ok(DiagnosticResult {
                ok: false,
                message: err.to_owned(),
            });
        }
    }

    // Daemon not running: open GNOME Keyboard settings directly.
    match Command::new("gnome-control-center")
        .arg("keyboard")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_) => Ok(DiagnosticResult {
            ok: true,
            message: "Configurações de Teclado do GNOME abertas.".to_owned(),
        }),
        Err(err) => Ok(DiagnosticResult {
            ok: false,
            message: format!(
                "Não foi possível abrir Configurações do GNOME (gnome-control-center keyboard): {err}"
            ),
        }),
    }
}

#[tauri::command]
async fn check_keyring_roundtrip(
    state: State<'_, SettingsAppState>,
) -> Result<DiagnosticResult, String> {
    let store = Arc::clone(&state.secret_store);
    let probe_value = format!("qw_probe_{}", std::process::id());

    if let Err(err) = store
        .set_secret(KEYRING_PROBE_SECRET_KEY, &probe_value)
        .await
    {
        tracing::warn!(
            target: "quickwrite::secrets",
            outcome = "write_failed",
            error_kind = %err,
            "keyring probe failed"
        );
        return Ok(DiagnosticResult {
            ok: false,
            message: format!("Falha ao gravar no GNOME Keyring: {err}"),
        });
    }

    let read_res = store.get_secret(KEYRING_PROBE_SECRET_KEY).await;
    let del_res = store.delete_secret(KEYRING_PROBE_SECRET_KEY).await;

    match (read_res, del_res) {
        (Ok(Some(found)), Ok(())) if found == probe_value => {
            tracing::info!(
                target: "quickwrite::secrets",
                outcome = "roundtrip_ok",
                "keyring probe succeeded"
            );
            Ok(DiagnosticResult {
                ok: true,
                message: "GNOME Keyring (oo7) validado: gravou, leu e removeu o segredo de teste com sucesso.".to_owned(),
            })
        }
        (Ok(other), del) => Ok(DiagnosticResult {
            ok: false,
            message: format!(
                "Leitura inesperada no Keyring (correspondência={}, limpeza={})",
                other.as_deref() == Some(probe_value.as_str()),
                del.is_ok()
            ),
        }),
        (Err(err), _) => Ok(DiagnosticResult {
            ok: false,
            message: format!("Falha ao ler do GNOME Keyring: {err}"),
        }),
    }
}

#[tauri::command]
fn emit_test_audit_log() -> DiagnosticResult {
    log_audit_event(&AuditEvent {
        operation: Operation::TranslatePtEn,
        provider_id: "settings_diagnostic".to_owned(),
        model_id: "none".to_owned(),
        latency_ms: 0,
        input_chars: 0,
        output_chars: 0,
        outcome: AuditOutcome::Success,
        error_kind: None,
    });
    DiagnosticResult {
        ok: true,
        message: "Evento de auditoria (apenas metadados) gravado no arquivo de log diário."
            .to_owned(),
    }
}

pub fn run() {
    let log_dir = default_log_dir();
    let logging_guard = init_logging(log_dir.clone()).ok();

    let state = SettingsAppState {
        config_path: default_config_path(),
        autostart_path: default_autostart_path(),
        socket_path: default_daemon_socket_path(),
        secret_store: Arc::new(Oo7SecretStore::new()),
        log_dir,
        restore_token_path: default_restore_token_path(),
        _logging_guard: logging_guard,
    };

    tauri::Builder::default()
        // Prevents opening two Settings windows if triggered repeatedly from the daemon/tray.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_settings_state,
            save_settings,
            save_api_key,
            delete_api_key,
            fetch_provider_models,
            test_connection,
            open_gnome_shortcuts,
            check_keyring_roundtrip,
            emit_test_audit_log
        ])
        .run(tauri::generate_context!())
        .expect("error while running QuickWrite Settings UI");
}
