use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use quickwrite_core::config::{
    APP_ID, AppConfig, LoadedConfig, default_config_path, default_restore_token_path,
    load_or_create_at,
};
use quickwrite_core::core::{AppStatus, Operation};
use quickwrite_core::logging::{
    AuditEvent, AuditOutcome, LoggingGuard, default_log_dir, init_logging, log_audit_event,
};
use quickwrite_core::secrets::{Oo7SecretStore, SecretStore};
use serde::Serialize;
use tauri::{Manager, State};

const SETTINGS_WINDOW_LABEL: &str = "settings";
const KEYRING_PROBE_SECRET_KEY: &str = "__quickwrite_phase2_probe__";

pub struct SettingsAppState {
    pub loaded_config: Mutex<LoadedConfig>,
    pub secret_store: Arc<dyn SecretStore>,
    pub log_dir: PathBuf,
    pub restore_token_path: PathBuf,
    pub _logging_guard: Option<LoggingGuard>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundationStatus {
    pub app_id: String,
    pub version: String,
    pub pid: u32,
    pub status_label: String,
    pub config_path: String,
    pub config_created_default: bool,
    pub config_warning: Option<String>,
    pub log_dir: String,
    pub restore_token_path: String,
    pub config: AppConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticResult {
    pub ok: bool,
    pub message: String,
}

#[tauri::command]
fn get_foundation_status(state: State<'_, SettingsAppState>) -> Result<FoundationStatus, String> {
    let loaded = state
        .loaded_config
        .lock()
        .map_err(|_| "config state lock poisoned".to_owned())?
        .clone();

    let status = if loaded.warning.is_some() {
        AppStatus::ConfigWarning
    } else if !loaded.config.provider.is_ready_for_requests() {
        AppStatus::NotConfigured
    } else {
        AppStatus::Ready
    };

    Ok(FoundationStatus {
        app_id: APP_ID.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        pid: std::process::id(),
        status_label: status.tray_label().to_owned(),
        config_path: loaded.path.display().to_string(),
        config_created_default: loaded.created_default,
        config_warning: loaded.warning,
        log_dir: state.log_dir.display().to_string(),
        restore_token_path: state.restore_token_path.display().to_string(),
        config: loaded.config,
    })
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
        provider_id: "phase2_diagnostic".to_owned(),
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

    let config_path = default_config_path();
    let loaded_config = load_or_create_at(&config_path);

    let state = SettingsAppState {
        loaded_config: Mutex::new(loaded_config),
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
            get_foundation_status,
            check_keyring_roundtrip,
            emit_test_audit_log
        ])
        .run(tauri::generate_context!())
        .expect("error while running QuickWrite Settings UI");
}
