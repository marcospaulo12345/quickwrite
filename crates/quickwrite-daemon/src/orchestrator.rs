//! Core QuickWrite operation orchestrator (Phase 4).
//!
//! Coordinates concurrency locking, cooperative cancellation (`CancellationToken`),
//! dynamic `config.toml` reload, direct GUI selection capture/paste with conservative clipboard
//! restoration, safe explicit clipboard mode for terminals (D-012), RAM-only last-original
//! recovery (AC-08), desktop notifications, and metadata-only `AuditEvent` logging.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use quickwrite_core::config::{AppConfig, ProviderConfig, load_or_create_at};
use quickwrite_core::core::{AppStatus, ExecutionMode, ShortcutAction};
use quickwrite_core::logging::{AuditEvent, AuditOutcome, log_audit_event};
use quickwrite_core::platform::{CaptureResult, ClipboardSnapshot, PasteOutcome};
use quickwrite_core::providers::{
    AiProvider, OpenAiCompatProvider, PipelineError, ProviderError, run_transform_pipeline,
};
use quickwrite_core::secrets::SecretStore;
use quickwrite_core::text::TextError;
use tokio_util::sync::CancellationToken;

use crate::notify::Notifier;
use crate::wayland::session::WaylandDesktopSession;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait DesktopSession: Send + Sync {
    fn snapshot_clipboard(&self) -> BoxFuture<'_, Result<ClipboardSnapshot, String>>;
    fn capture_selection(
        &self,
        capture_timeout_ms: u64,
    ) -> BoxFuture<'_, Result<CaptureResult, String>>;
    fn paste_text<'a>(
        &'a self,
        text: &'a str,
        confirm_timeout_ms: u64,
    ) -> BoxFuture<'a, Result<PasteOutcome, String>>;
    fn write_clipboard_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>>;
}

impl DesktopSession for WaylandDesktopSession {
    fn snapshot_clipboard(&self) -> BoxFuture<'_, Result<ClipboardSnapshot, String>> {
        Box::pin(async move { WaylandDesktopSession::snapshot_clipboard(self).await })
    }

    fn capture_selection(
        &self,
        capture_timeout_ms: u64,
    ) -> BoxFuture<'_, Result<CaptureResult, String>> {
        Box::pin(
            async move { WaylandDesktopSession::capture_selection(self, capture_timeout_ms).await },
        )
    }

    fn paste_text<'a>(
        &'a self,
        text: &'a str,
        confirm_timeout_ms: u64,
    ) -> BoxFuture<'a, Result<PasteOutcome, String>> {
        Box::pin(
            async move { WaylandDesktopSession::paste_text(self, text, confirm_timeout_ms).await },
        )
    }

    fn write_clipboard_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move { WaylandDesktopSession::write_clipboard_text(self, text).await })
    }
}

pub trait ProviderFactory: Send + Sync {
    fn build(&self, config: &AppConfig) -> Result<Arc<dyn AiProvider>, ProviderError>;
}

/// Caches the `OpenAiCompatProvider` (and its pooled `reqwest::Client`) across calls while
/// rebuilding automatically whenever `[provider]` in `config.toml` changes.
pub struct LiveProviderFactory {
    secret_store: Arc<dyn SecretStore>,
    cached: Mutex<Option<(ProviderConfig, Arc<dyn AiProvider>)>>,
}

impl LiveProviderFactory {
    pub fn new(secret_store: Arc<dyn SecretStore>) -> Self {
        Self {
            secret_store,
            cached: Mutex::new(None),
        }
    }
}

impl ProviderFactory for LiveProviderFactory {
    fn build(&self, config: &AppConfig) -> Result<Arc<dyn AiProvider>, ProviderError> {
        if let Ok(guard) = self.cached.lock()
            && let Some((cached_cfg, provider)) = guard.as_ref()
            && cached_cfg == &config.provider
        {
            return Ok(Arc::clone(provider));
        }

        let built: Arc<dyn AiProvider> = Arc::new(OpenAiCompatProvider::new(
            config.provider.clone(),
            Arc::clone(&self.secret_store),
        )?);

        if let Ok(mut guard) = self.cached.lock() {
            *guard = Some((config.provider.clone(), Arc::clone(&built)));
        }

        Ok(built)
    }
}

pub trait StatusSink: Send + Sync {
    fn update_ui_state(
        &self,
        status: AppStatus,
        is_busy: bool,
        has_last_original: bool,
        detail: Option<String>,
    );
}

pub struct Orchestrator {
    config_path: PathBuf,
    session: Arc<dyn DesktopSession>,
    provider_factory: Arc<dyn ProviderFactory>,
    notifier: Arc<dyn Notifier>,
    status_sink: Arc<dyn StatusSink>,
    active_cancel: Mutex<Option<CancellationToken>>,
    last_original: Mutex<Option<String>>,
}

impl Orchestrator {
    pub fn new(
        config_path: PathBuf,
        session: Arc<dyn DesktopSession>,
        provider_factory: Arc<dyn ProviderFactory>,
        notifier: Arc<dyn Notifier>,
        status_sink: Arc<dyn StatusSink>,
    ) -> Self {
        Self {
            config_path,
            session,
            provider_factory,
            notifier,
            status_sink,
            active_cancel: Mutex::new(None),
            last_original: Mutex::new(None),
        }
    }

    pub fn has_last_original(&self) -> bool {
        self.last_original
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    pub fn cancel_active(&self) -> bool {
        if let Ok(guard) = self.active_cancel.lock()
            && let Some(token) = guard.as_ref()
        {
            token.cancel();
            tracing::info!(
                target: "quickwrite::orchestrator",
                "cancellation requested for in-flight operation"
            );
            return true;
        }
        false
    }

    fn try_acquire_run(&self) -> Option<CancellationToken> {
        let mut guard = self.active_cancel.lock().ok()?;
        if guard.is_some() {
            return None;
        }
        let token = CancellationToken::new();
        *guard = Some(token.clone());
        Some(token)
    }

    fn release_run(&self) {
        if let Ok(mut guard) = self.active_cancel.lock() {
            *guard = None;
        }
    }

    fn set_last_original(&self, text: String) {
        if let Ok(mut guard) = self.last_original.lock() {
            *guard = Some(text);
        }
    }

    pub async fn restore_last_original(&self) {
        let original = self.last_original.lock().ok().and_then(|g| g.clone());
        let Some(text) = original else {
            self.notifier
                .info("QuickWrite", "Nenhum texto original em memória.");
            return;
        };

        match self.session.write_clipboard_text(&text).await {
            Ok(()) => {
                tracing::info!(
                    target: "quickwrite::orchestrator",
                    chars = text.chars().count(),
                    "restored last original text from RAM to clipboard"
                );
                self.notifier.info(
                    "QuickWrite",
                    "Texto original restaurado no clipboard — cole com Ctrl+V / Ctrl+Shift+V.",
                );
            }
            Err(err) => {
                tracing::error!(
                    target: "quickwrite::orchestrator",
                    error = %err,
                    "failed to restore last original to clipboard"
                );
                self.notifier.error(
                    "QuickWrite: Erro no clipboard",
                    "Não foi possível copiar o texto original para o clipboard.",
                );
            }
        }
    }

    pub async fn execute_action(&self, action: ShortcutAction) {
        let Some(cancel_token) = self.try_acquire_run() else {
            self.notifier.info(
                "QuickWrite",
                "Já existe uma operação em andamento. Aguarde ou cancele pelo ícone da barra superior.",
            );
            return;
        };

        let (final_status, detail) = self.run_guarded(action, cancel_token).await;
        self.release_run();
        self.status_sink
            .update_ui_state(final_status, false, self.has_last_original(), detail);
    }

    async fn run_guarded(
        &self,
        action: ShortcutAction,
        cancel_token: CancellationToken,
    ) -> (AppStatus, Option<String>) {
        let loaded = load_or_create_at(&self.config_path);
        let config = loaded.config;

        if loaded.warning.is_some() {
            self.notifier.error_with_open_settings(
                "QuickWrite: Aviso na configuração",
                "Erro ao ler config.toml (arquivo mantido intacto). Abra Configurações para corrigir.",
            );
            return (
                AppStatus::ConfigWarning,
                Some("config.toml inválido (mantido intacto)".to_owned()),
            );
        }

        if !config.provider.is_ready_for_requests() {
            self.notifier.error_with_open_settings(
                "QuickWrite: API não configurada",
                "Abra Configurações para confirmar a privacidade e cadastrar sua chave de API.",
            );
            return (
                AppStatus::NotConfigured,
                Some("Confirme privacidade e chave em Configurações".to_owned()),
            );
        }

        let provider_label = if config.provider.name.trim().is_empty() {
            "openai_compat".to_owned()
        } else {
            config.provider.name.trim().to_lowercase()
        };
        let model_label = config.provider.model.trim().to_owned();

        self.status_sink.update_ui_state(
            AppStatus::Processing,
            true,
            self.has_last_original(),
            Some(action.operation.label_pt().to_owned()),
        );

        // 1. Capture input (GUI selection vs. explicit clipboard mode for terminals).
        let (original_text, previous_clipboard) = match action.mode {
            ExecutionMode::DirectSelection => {
                let previous = match self.session.snapshot_clipboard().await {
                    Ok(snap) => snap,
                    Err(err) => {
                        tracing::error!(
                            target: "quickwrite::orchestrator",
                            error = %err,
                            "failed snapshotting clipboard before capture"
                        );
                        self.record_audit(
                            action,
                            &provider_label,
                            &model_label,
                            0,
                            0,
                            0,
                            AuditOutcome::Error,
                            Some("portal_clipboard_snapshot"),
                        );
                        self.notifier.error(
                            "QuickWrite: Portal indisponível",
                            "Não foi possível acessar o clipboard do Wayland. Use 'Reconectar Portais' no tray.",
                        );
                        return (
                            AppStatus::Error,
                            Some("Portal Clipboard indisponível".to_owned()),
                        );
                    }
                };

                match self
                    .session
                    .capture_selection(config.limits.capture_timeout_ms)
                    .await
                {
                    Ok(CaptureResult::NoSelection) => {
                        self.record_audit(
                            action,
                            &provider_label,
                            &model_label,
                            0,
                            0,
                            0,
                            AuditOutcome::NoSelection,
                            None,
                        );
                        self.notifier
                            .info("QuickWrite", "Nenhum texto selecionado.");
                        return (AppStatus::Ready, None);
                    }
                    Ok(CaptureResult::Selected(text)) => (text, Some(previous)),
                    Err(err) => {
                        tracing::error!(
                            target: "quickwrite::orchestrator",
                            error = %err,
                            "failed capturing selection via Wayland portal"
                        );
                        self.record_audit(
                            action,
                            &provider_label,
                            &model_label,
                            0,
                            0,
                            0,
                            AuditOutcome::Error,
                            Some("portal_capture_failed"),
                        );
                        self.notifier.error(
                            "QuickWrite: Falha na captura",
                            "Não foi possível capturar a seleção via Portal Wayland. Tente 'Reconectar Portais' no tray.",
                        );
                        return (
                            AppStatus::Error,
                            Some("Falha ao capturar seleção".to_owned()),
                        );
                    }
                }
            }
            ExecutionMode::ExplicitClipboard => match self.session.snapshot_clipboard().await {
                Ok(ClipboardSnapshot::Text(text)) if !text.trim().is_empty() => (text, None),
                Ok(ClipboardSnapshot::NonText(_)) => {
                    self.record_audit(
                        action,
                        &provider_label,
                        &model_label,
                        0,
                        0,
                        0,
                        AuditOutcome::NoSelection,
                        Some("clipboard_non_text"),
                    );
                    self.notifier.info(
                        "QuickWrite (Clipboard)",
                        "O clipboard não contém texto simples.",
                    );
                    return (AppStatus::Ready, None);
                }
                Ok(ClipboardSnapshot::Empty) | Ok(ClipboardSnapshot::Text(_)) => {
                    self.record_audit(
                        action,
                        &provider_label,
                        &model_label,
                        0,
                        0,
                        0,
                        AuditOutcome::NoSelection,
                        Some("clipboard_empty"),
                    );
                    self.notifier.info(
                        "QuickWrite (Clipboard)",
                        "Clipboard vazio — copie o texto primeiro (Ctrl+Shift+C).",
                    );
                    return (AppStatus::Ready, None);
                }
                Err(err) => {
                    tracing::error!(
                        target: "quickwrite::orchestrator",
                        error = %err,
                        "failed reading clipboard in explicit clipboard mode"
                    );
                    self.record_audit(
                        action,
                        &provider_label,
                        &model_label,
                        0,
                        0,
                        0,
                        AuditOutcome::Error,
                        Some("portal_clipboard_read"),
                    );
                    self.notifier.error(
                        "QuickWrite: Erro no clipboard",
                        "Não foi possível ler o clipboard via Portal Wayland.",
                    );
                    return (AppStatus::Error, Some("Erro ao ler clipboard".to_owned()));
                }
            },
        };

        let input_chars = original_text.chars().count();

        // 2. Build/reuse provider and execute safe deterministic masking + AI pipeline.
        let provider = match self.provider_factory.build(&config) {
            Ok(p) => p,
            Err(err) => {
                self.record_audit(
                    action,
                    &provider_label,
                    &model_label,
                    0,
                    input_chars,
                    0,
                    AuditOutcome::Error,
                    Some(err.error_kind()),
                );
                let msg = err.to_string();
                self.notifier
                    .error_with_open_settings("QuickWrite: Configuração do provedor", &msg);
                return (AppStatus::Error, Some(msg));
            }
        };

        let result = match run_transform_pipeline(
            provider.as_ref(),
            action.operation,
            &original_text,
            config.limits.max_chars,
            config.limits.timeout_ms,
            cancel_token,
        )
        .await
        {
            Ok(ok) => ok,
            Err(err) => {
                let is_cancelled = matches!(err, PipelineError::Provider(ProviderError::Cancelled));
                let is_not_configured = matches!(
                    err,
                    PipelineError::Provider(
                        ProviderError::MissingApiKey | ProviderError::PrivacyNotAcknowledged
                    )
                );
                let needs_settings_action = is_not_configured
                    || matches!(
                        err,
                        PipelineError::Provider(
                            ProviderError::AuthFailed { .. }
                                | ProviderError::ModelNotFound
                                | ProviderError::InvalidConfig(_)
                        )
                    );

                self.record_audit(
                    action,
                    &provider_label,
                    &model_label,
                    0,
                    input_chars,
                    0,
                    if is_cancelled {
                        AuditOutcome::Cancelled
                    } else {
                        AuditOutcome::Error
                    },
                    Some(err.error_kind()),
                );

                if is_cancelled {
                    self.notifier.info("QuickWrite", "Operação cancelada.");
                    return (AppStatus::Ready, None);
                }

                let title = format!("QuickWrite: {}", action.operation.label_pt());
                let body = friendly_pipeline_error(&err);
                if needs_settings_action {
                    self.notifier.error_with_open_settings(&title, &body);
                } else {
                    self.notifier.error(&title, &body);
                }

                let tray_detail = concise_tray_error(&err);
                return if is_not_configured {
                    (AppStatus::NotConfigured, Some(tray_detail))
                } else {
                    (AppStatus::Error, Some(tray_detail))
                };
            }
        };

        // 3. Store last original strictly in RAM (AC-08) before applying output.
        self.set_last_original(original_text);

        // 4. Deliver output according to execution mode.
        match action.mode {
            ExecutionMode::DirectSelection => {
                let confirm_ms = config.limits.clipboard_restore_delay_ms.max(400);
                match self
                    .session
                    .paste_text(&result.output_text, confirm_ms)
                    .await
                {
                    Ok(PasteOutcome::ConfirmedByTarget) => {
                        if config.behavior.restore_clipboard
                            && let Some(ClipboardSnapshot::Text(prev_text)) = previous_clipboard
                        {
                            if config.limits.clipboard_restore_delay_ms > 0 {
                                tokio::time::sleep(Duration::from_millis(
                                    config.limits.clipboard_restore_delay_ms,
                                ))
                                .await;
                            }
                            if let Err(err) = self.session.write_clipboard_text(&prev_text).await {
                                tracing::warn!(
                                    target: "quickwrite::orchestrator",
                                    error = %err,
                                    "failed to restore previous clipboard text after paste"
                                );
                            }
                        }

                        self.record_audit(
                            action,
                            &result.provider_id,
                            &result.model_id,
                            result.latency_ms,
                            result.input_chars,
                            result.output_chars,
                            AuditOutcome::Success,
                            None,
                        );
                        (AppStatus::Ready, None)
                    }
                    Ok(PasteOutcome::UnconfirmedTimeout) => {
                        // Target app did not confirm reading our selection via SelectionTransfer:
                        // keep transformed result in clipboard (DO NOT overwrite with old clipboard).
                        self.record_audit(
                            action,
                            &result.provider_id,
                            &result.model_id,
                            result.latency_ms,
                            result.input_chars,
                            result.output_chars,
                            AuditOutcome::FallbackClipboard,
                            None,
                        );
                        self.notifier.clipboard_ready_with_restore(
                            &format!("QuickWrite: {}", action.operation.label_pt()),
                            "Colagem automática não confirmada — resultado pronto no clipboard (Ctrl+V).",
                        );
                        (AppStatus::Ready, None)
                    }
                    Err(err) => {
                        tracing::error!(
                            target: "quickwrite::orchestrator",
                            error = %err,
                            "failed publishing or pasting transformed result"
                        );
                        self.record_audit(
                            action,
                            &result.provider_id,
                            &result.model_id,
                            result.latency_ms,
                            result.input_chars,
                            result.output_chars,
                            AuditOutcome::Error,
                            Some("portal_paste_failed"),
                        );
                        self.notifier.error(
                            "QuickWrite: Falha ao colar",
                            "Não foi possível aplicar o resultado no clipboard. Texto original mantido.",
                        );
                        (
                            AppStatus::Error,
                            Some("Falha ao aplicar colagem".to_owned()),
                        )
                    }
                }
            }
            ExecutionMode::ExplicitClipboard => {
                match self.session.write_clipboard_text(&result.output_text).await {
                    Ok(()) => {
                        self.record_audit(
                            action,
                            &result.provider_id,
                            &result.model_id,
                            result.latency_ms,
                            result.input_chars,
                            result.output_chars,
                            AuditOutcome::Success,
                            None,
                        );
                        self.notifier.clipboard_ready_with_restore(
                            &format!("QuickWrite (Clipboard): {}", action.operation.label_pt()),
                            "Resultado pronto no clipboard — cole com Ctrl+Shift+V.",
                        );
                        (AppStatus::Ready, None)
                    }
                    Err(err) => {
                        tracing::error!(
                            target: "quickwrite::orchestrator",
                            error = %err,
                            "failed writing transformed text to clipboard in explicit mode"
                        );
                        self.record_audit(
                            action,
                            &result.provider_id,
                            &result.model_id,
                            result.latency_ms,
                            result.input_chars,
                            result.output_chars,
                            AuditOutcome::Error,
                            Some("portal_clipboard_write"),
                        );
                        self.notifier.error(
                            "QuickWrite: Erro no clipboard",
                            "Não foi possível gravar o resultado no clipboard.",
                        );
                        (
                            AppStatus::Error,
                            Some("Erro ao gravar clipboard".to_owned()),
                        )
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_audit(
        &self,
        action: ShortcutAction,
        provider_id: &str,
        model_id: &str,
        latency_ms: u64,
        input_chars: usize,
        output_chars: usize,
        outcome: AuditOutcome,
        error_kind: Option<&str>,
    ) {
        log_audit_event(&AuditEvent {
            operation: action.operation,
            provider_id: provider_id.to_owned(),
            model_id: model_id.to_owned(),
            latency_ms,
            input_chars,
            output_chars,
            outcome,
            error_kind: error_kind.map(ToOwned::to_owned),
        });
    }
}

fn concise_tray_error(err: &PipelineError) -> String {
    match err {
        PipelineError::Text(TextError::ExceedsMaxChars { actual, max_chars }) => {
            format!("Texto acima do limite ({actual}/{max_chars} chars)")
        }
        PipelineError::Text(
            TextError::CorruptedPlaceholder { .. }
            | TextError::MalformedPlaceholderMarker
            | TextError::CorruptedInlineCode { .. },
        ) => "IA alterou código/URL (abortado)".to_owned(),
        PipelineError::Text(TextError::EmptyOutput) => "Resposta vazia da API".to_owned(),
        PipelineError::Text(TextError::EmptyInput) => "Seleção vazia".to_owned(),
        PipelineError::Provider(ProviderError::MissingApiKey) => {
            "Chave de API ausente no Keyring".to_owned()
        }
        PipelineError::Provider(ProviderError::PrivacyNotAcknowledged) => {
            "Privacidade não confirmada".to_owned()
        }
        PipelineError::Provider(ProviderError::AuthFailed { status }) => {
            format!("Falha de autenticação (HTTP {status})")
        }
        PipelineError::Provider(ProviderError::RateLimited {
            retry_after_secs: Some(s),
        }) => format!("Limite 429 (aguarde ~{s}s)"),
        PipelineError::Provider(ProviderError::RateLimited {
            retry_after_secs: None,
        }) => "Limite de requisições (HTTP 429)".to_owned(),
        PipelineError::Provider(ProviderError::ModelNotFound) => {
            "Modelo/endpoint não encontrado (404)".to_owned()
        }
        PipelineError::Provider(ProviderError::Timeout { timeout_ms }) => {
            format!("Timeout após {}s", timeout_ms / 1000)
        }
        PipelineError::Provider(other) => other.to_string(),
    }
}

fn friendly_pipeline_error(err: &PipelineError) -> String {
    match err {
        PipelineError::Text(TextError::ExceedsMaxChars { actual, max_chars }) => format!(
            "Seleção muito longa ({actual} caracteres; limite configurado: {max_chars}). Texto original mantido."
        ),
        PipelineError::Text(
            TextError::CorruptedPlaceholder { .. }
            | TextError::MalformedPlaceholderMarker
            | TextError::CorruptedInlineCode { .. },
        ) => "A IA alterou um bloco de código, URL ou trecho `inline`. Operação abortada e texto original mantido."
            .to_owned(),
        PipelineError::Text(TextError::EmptyOutput) => {
            "A API retornou uma resposta vazia. Texto original mantido.".to_owned()
        }
        PipelineError::Text(TextError::EmptyInput) => "Nenhum texto selecionado.".to_owned(),
        PipelineError::Provider(provider_err) => {
            format!("{provider_err}. Texto original mantido.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    use quickwrite_core::config::save_at;
    use quickwrite_core::core::Operation;
    use quickwrite_core::providers::{TransformRequest, TransformResponse};

    fn unique_config_path(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "quickwrite-orch-test-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.toml")
    }

    fn write_ready_config(path: &std::path::Path, restore_clipboard: bool) {
        let mut cfg = AppConfig::default();
        cfg.provider.privacy_acknowledged = true;
        cfg.limits.clipboard_restore_delay_ms = 0;
        cfg.behavior.restore_clipboard = restore_clipboard;
        save_at(path, &cfg).unwrap();
    }

    struct MockDesktopSession {
        snapshot: Mutex<ClipboardSnapshot>,
        capture: Mutex<CaptureResult>,
        paste_outcome: Mutex<PasteOutcome>,
        capture_calls: AtomicUsize,
        paste_calls: AtomicUsize,
        written_history: Mutex<Vec<String>>,
    }

    impl MockDesktopSession {
        fn new(
            snapshot: ClipboardSnapshot,
            capture: CaptureResult,
            paste_outcome: PasteOutcome,
        ) -> Self {
            Self {
                snapshot: Mutex::new(snapshot),
                capture: Mutex::new(capture),
                paste_outcome: Mutex::new(paste_outcome),
                capture_calls: AtomicUsize::new(0),
                paste_calls: AtomicUsize::new(0),
                written_history: Mutex::new(Vec::new()),
            }
        }
    }

    impl DesktopSession for MockDesktopSession {
        fn snapshot_clipboard(&self) -> BoxFuture<'_, Result<ClipboardSnapshot, String>> {
            let snap = self.snapshot.lock().unwrap().clone();
            Box::pin(async move { Ok(snap) })
        }

        fn capture_selection(
            &self,
            _capture_timeout_ms: u64,
        ) -> BoxFuture<'_, Result<CaptureResult, String>> {
            self.capture_calls.fetch_add(1, Ordering::SeqCst);
            let res = self.capture.lock().unwrap().clone();
            Box::pin(async move { Ok(res) })
        }

        fn paste_text<'a>(
            &'a self,
            text: &'a str,
            _confirm_timeout_ms: u64,
        ) -> BoxFuture<'a, Result<PasteOutcome, String>> {
            self.paste_calls.fetch_add(1, Ordering::SeqCst);
            self.written_history.lock().unwrap().push(text.to_owned());
            let outcome = *self.paste_outcome.lock().unwrap();
            Box::pin(async move { Ok(outcome) })
        }

        fn write_clipboard_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>> {
            self.written_history.lock().unwrap().push(text.to_owned());
            Box::pin(async move { Ok(()) })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum MockNotif {
        Info(String, String),
        Error(String, String),
        ErrorOpenSettings(String, String),
        ClipboardReady(String, String),
    }

    #[derive(Default)]
    struct MockNotifier {
        events: Mutex<Vec<MockNotif>>,
    }

    impl Notifier for MockNotifier {
        fn info(&self, summary: &str, body: &str) {
            self.events
                .lock()
                .unwrap()
                .push(MockNotif::Info(summary.to_owned(), body.to_owned()));
        }

        fn error(&self, summary: &str, body: &str) {
            self.events
                .lock()
                .unwrap()
                .push(MockNotif::Error(summary.to_owned(), body.to_owned()));
        }

        fn error_with_open_settings(&self, summary: &str, body: &str) {
            self.events
                .lock()
                .unwrap()
                .push(MockNotif::ErrorOpenSettings(
                    summary.to_owned(),
                    body.to_owned(),
                ));
        }

        fn clipboard_ready_with_restore(&self, summary: &str, body: &str) {
            self.events.lock().unwrap().push(MockNotif::ClipboardReady(
                summary.to_owned(),
                body.to_owned(),
            ));
        }
    }

    type StatusUpdate = (AppStatus, bool, bool, Option<String>);

    #[derive(Default)]
    struct MockStatusSink {
        updates: Mutex<Vec<StatusUpdate>>,
    }

    impl StatusSink for MockStatusSink {
        fn update_ui_state(
            &self,
            status: AppStatus,
            is_busy: bool,
            has_last_original: bool,
            detail: Option<String>,
        ) {
            self.updates
                .lock()
                .unwrap()
                .push((status, is_busy, has_last_original, detail));
        }
    }

    struct MockAiProvider {
        model: String,
        delay_ms: u64,
        result: Mutex<Result<String, &'static str>>,
        calls: AtomicUsize,
    }

    impl MockAiProvider {
        fn ok(model: &str, text: &str, delay_ms: u64) -> Self {
            Self {
                model: model.to_owned(),
                delay_ms,
                result: Mutex::new(Ok(text.to_owned())),
                calls: AtomicUsize::new(0),
            }
        }

        fn err(model: &str, kind: &'static str) -> Self {
            Self {
                model: model.to_owned(),
                delay_ms: 0,
                result: Mutex::new(Err(kind)),
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl AiProvider for MockAiProvider {
        fn id(&self) -> &str {
            "mock-groq"
        }

        fn model(&self) -> &str {
            &self.model
        }

        fn is_remote(&self) -> bool {
            true
        }

        fn transform<'a>(
            &'a self,
            request: TransformRequest,
        ) -> BoxFuture<'a, Result<TransformResponse, ProviderError>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let delay_ms = self.delay_ms;
            let res = self.result.lock().unwrap().clone();
            let model = self.model.clone();
            Box::pin(async move {
                if delay_ms > 0 {
                    tokio::select! {
                        _ = request.cancel_token.cancelled() => return Err(ProviderError::Cancelled),
                        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                    }
                }
                if request.cancel_token.is_cancelled() {
                    return Err(ProviderError::Cancelled);
                }
                match res {
                    Ok(output_text) => Ok(TransformResponse {
                        output_text,
                        latency_ms: 55,
                        provider_id: "mock-groq".to_owned(),
                        model_id: model,
                    }),
                    Err("rate_limited") => Err(ProviderError::RateLimited {
                        retry_after_secs: Some(5),
                    }),
                    Err(_) => Err(ProviderError::MissingApiKey),
                }
            })
        }
    }

    struct StaticFactory {
        provider: Arc<MockAiProvider>,
        seen_models: Mutex<Vec<String>>,
    }

    impl StaticFactory {
        fn new(provider: Arc<MockAiProvider>) -> Self {
            Self {
                provider,
                seen_models: Mutex::new(Vec::new()),
            }
        }
    }

    impl ProviderFactory for StaticFactory {
        fn build(&self, config: &AppConfig) -> Result<Arc<dyn AiProvider>, ProviderError> {
            self.seen_models
                .lock()
                .unwrap()
                .push(config.provider.model.clone());
            Ok(Arc::clone(&self.provider) as Arc<dyn AiProvider>)
        }
    }

    #[tokio::test]
    async fn direct_selection_happy_path_pastes_restores_clipboard_and_stores_last_original() {
        let cfg_path = unique_config_path("direct-ok");
        write_ready_config(&cfg_path, true);

        let session = Arc::new(MockDesktopSession::new(
            ClipboardSnapshot::Text("OLD_CLIPBOARD".to_owned()),
            CaptureResult::Selected("Corrija `foo` em https://example.com".to_owned()),
            PasteOutcome::ConfirmedByTarget,
        ));
        let provider = Arc::new(MockAiProvider::ok(
            "openai/gpt-oss-120b",
            "Fix `foo` at [[QW_URL_0]]",
            0,
        ));
        let factory = Arc::new(StaticFactory::new(Arc::clone(&provider)));
        let notifier = Arc::new(MockNotifier::default());
        let sink = Arc::new(MockStatusSink::default());

        let orch = Orchestrator::new(
            cfg_path.clone(),
            Arc::clone(&session) as Arc<dyn DesktopSession>,
            factory,
            Arc::clone(&notifier) as Arc<dyn Notifier>,
            Arc::clone(&sink) as Arc<dyn StatusSink>,
        );

        orch.execute_action(ShortcutAction::new(
            Operation::TranslatePtEn,
            ExecutionMode::DirectSelection,
        ))
        .await;

        // First write is pasted result; second write is restored previous clipboard.
        let writes = session.written_history.lock().unwrap().clone();
        assert_eq!(
            writes,
            vec!["Fix `foo` at https://example.com", "OLD_CLIPBOARD"]
        );
        // Direct GUI success must stay silent (zero desktop notification spam).
        assert!(notifier.events.lock().unwrap().is_empty());
        assert!(orch.has_last_original());

        // Restoring last original from RAM copies exact original text to clipboard.
        orch.restore_last_original().await;
        let writes_after = session.written_history.lock().unwrap().clone();
        assert_eq!(
            writes_after.last().map(String::as_str),
            Some("Corrija `foo` em https://example.com")
        );

        let _ = fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[tokio::test]
    async fn direct_selection_empty_never_calls_provider_or_touches_clipboard() {
        let cfg_path = unique_config_path("no-sel");
        write_ready_config(&cfg_path, true);

        let session = Arc::new(MockDesktopSession::new(
            ClipboardSnapshot::Text("KEEP_ME".to_owned()),
            CaptureResult::NoSelection,
            PasteOutcome::ConfirmedByTarget,
        ));
        let provider = Arc::new(MockAiProvider::ok("m", "unused", 0));
        let notifier = Arc::new(MockNotifier::default());
        let sink = Arc::new(MockStatusSink::default());

        let orch = Orchestrator::new(
            cfg_path.clone(),
            Arc::clone(&session) as Arc<dyn DesktopSession>,
            Arc::new(StaticFactory::new(Arc::clone(&provider))),
            Arc::clone(&notifier) as Arc<dyn Notifier>,
            sink,
        );

        orch.execute_action(ShortcutAction::new(
            Operation::FixPt,
            ExecutionMode::DirectSelection,
        ))
        .await;

        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
        assert!(session.written_history.lock().unwrap().is_empty());
        assert_eq!(
            notifier.events.lock().unwrap().as_slice(),
            &[MockNotif::Info(
                "QuickWrite".to_owned(),
                "Nenhum texto selecionado.".to_owned()
            )]
        );

        let _ = fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[tokio::test]
    async fn unconfirmed_paste_keeps_transformed_result_in_clipboard_with_fallback_notification() {
        let cfg_path = unique_config_path("fallback");
        write_ready_config(&cfg_path, true);

        let session = Arc::new(MockDesktopSession::new(
            ClipboardSnapshot::Text("OLD_CLIPBOARD".to_owned()),
            CaptureResult::Selected("texto em pt".to_owned()),
            PasteOutcome::UnconfirmedTimeout,
        ));
        let provider = Arc::new(MockAiProvider::ok("m", "text in en", 0));
        let notifier = Arc::new(MockNotifier::default());

        let orch = Orchestrator::new(
            cfg_path.clone(),
            Arc::clone(&session) as Arc<dyn DesktopSession>,
            Arc::new(StaticFactory::new(provider)),
            Arc::clone(&notifier) as Arc<dyn Notifier>,
            Arc::new(MockStatusSink::default()),
        );

        orch.execute_action(ShortcutAction::new(
            Operation::TranslatePtEn,
            ExecutionMode::DirectSelection,
        ))
        .await;

        // Must NOT overwrite transformed text with OLD_CLIPBOARD!
        assert_eq!(
            session.written_history.lock().unwrap().as_slice(),
            &["text in en"]
        );
        assert!(matches!(
            notifier.events.lock().unwrap().as_slice(),
            [MockNotif::ClipboardReady(_, _)]
        ));

        let _ = fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[tokio::test]
    async fn explicit_clipboard_mode_for_terminals_never_injects_copy_or_paste() {
        let cfg_path = unique_config_path("terminal-clip");
        write_ready_config(&cfg_path, true);

        let session = Arc::new(MockDesktopSession::new(
            ClipboardSnapshot::Text("melhore esse prompt".to_owned()),
            CaptureResult::NoSelection,
            PasteOutcome::ConfirmedByTarget,
        ));
        let provider = Arc::new(MockAiProvider::ok("m", "Melhore este prompt.", 0));
        let notifier = Arc::new(MockNotifier::default());

        let orch = Orchestrator::new(
            cfg_path.clone(),
            Arc::clone(&session) as Arc<dyn DesktopSession>,
            Arc::new(StaticFactory::new(provider)),
            Arc::clone(&notifier) as Arc<dyn Notifier>,
            Arc::new(MockStatusSink::default()),
        );

        orch.execute_action(ShortcutAction::new(
            Operation::ImprovePrompt,
            ExecutionMode::ExplicitClipboard,
        ))
        .await;

        assert_eq!(session.capture_calls.load(Ordering::SeqCst), 0);
        assert_eq!(session.paste_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            session.written_history.lock().unwrap().as_slice(),
            &["Melhore este prompt."]
        );
        assert!(matches!(
            notifier.events.lock().unwrap().as_slice(),
            [MockNotif::ClipboardReady(_, _)]
        ));

        let _ = fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[tokio::test]
    async fn blocks_concurrent_trigger_and_supports_cooperative_cancellation() {
        let cfg_path = unique_config_path("conc-cancel");
        write_ready_config(&cfg_path, true);

        let session = Arc::new(MockDesktopSession::new(
            ClipboardSnapshot::Text("texto longo".to_owned()),
            CaptureResult::Selected("texto longo".to_owned()),
            PasteOutcome::ConfirmedByTarget,
        ));
        let provider = Arc::new(MockAiProvider::ok("m", "long text", 400));
        let notifier = Arc::new(MockNotifier::default());

        let orch = Arc::new(Orchestrator::new(
            cfg_path.clone(),
            Arc::clone(&session) as Arc<dyn DesktopSession>,
            Arc::new(StaticFactory::new(Arc::clone(&provider))),
            Arc::clone(&notifier) as Arc<dyn Notifier>,
            Arc::new(MockStatusSink::default()),
        ));

        let o1 = Arc::clone(&orch);
        let first = tokio::spawn(async move {
            o1.execute_action(ShortcutAction::new(
                Operation::TranslatePtEn,
                ExecutionMode::DirectSelection,
            ))
            .await;
        });

        tokio::time::sleep(Duration::from_millis(35)).await;
        // Second concurrent trigger must be rejected without calling provider a second time.
        orch.execute_action(ShortcutAction::new(
            Operation::FixPt,
            ExecutionMode::DirectSelection,
        ))
        .await;
        assert!(orch.cancel_active());
        first.await.unwrap();

        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
        assert!(session.written_history.lock().unwrap().is_empty());
        let events = notifier.events.lock().unwrap().clone();
        assert!(events.iter().any(|e| matches!(
            e,
            MockNotif::Info(_, body) if body.contains("Já existe uma operação")
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            MockNotif::Info(_, body) if body.contains("Operação cancelada")
        )));

        let _ = fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[tokio::test]
    async fn aborts_cleanly_on_unacknowledged_privacy_rate_limit_and_reloads_config() {
        let cfg_path = unique_config_path("privacy-reload");
        // Default config has privacy_acknowledged = false -> must block BEFORE capture!
        let mut cfg = AppConfig::default();
        save_at(&cfg_path, &cfg).unwrap();

        let session = Arc::new(MockDesktopSession::new(
            ClipboardSnapshot::Text("oi".to_owned()),
            CaptureResult::Selected("oi".to_owned()),
            PasteOutcome::ConfirmedByTarget,
        ));
        let provider = Arc::new(MockAiProvider::err("m", "rate_limited"));
        let factory = Arc::new(StaticFactory::new(Arc::clone(&provider)));
        let notifier = Arc::new(MockNotifier::default());
        let sink = Arc::new(MockStatusSink::default());

        let orch = Orchestrator::new(
            cfg_path.clone(),
            Arc::clone(&session) as Arc<dyn DesktopSession>,
            Arc::clone(&factory) as Arc<dyn ProviderFactory>,
            Arc::clone(&notifier) as Arc<dyn Notifier>,
            Arc::clone(&sink) as Arc<dyn StatusSink>,
        );

        orch.execute_action(ShortcutAction::new(
            Operation::TranslatePtEn,
            ExecutionMode::DirectSelection,
        ))
        .await;
        assert_eq!(session.capture_calls.load(Ordering::SeqCst), 0);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            sink.updates.lock().unwrap().last().map(|u| u.0),
            Some(AppStatus::NotConfigured)
        );
        assert!(matches!(
            notifier.events.lock().unwrap().last(),
            Some(MockNotif::ErrorOpenSettings(_, _))
        ));

        // Update config.toml dynamically on disk without restarting orchestrator.
        cfg.provider.privacy_acknowledged = true;
        cfg.provider.model = "qwen/qwen3.8-27b".to_owned();
        save_at(&cfg_path, &cfg).unwrap();

        orch.execute_action(ShortcutAction::new(
            Operation::TranslatePtEn,
            ExecutionMode::DirectSelection,
        ))
        .await;
        assert_eq!(
            factory.seen_models.lock().unwrap().as_slice(),
            &["qwen/qwen3.8-27b"]
        );
        assert_eq!(session.paste_calls.load(Ordering::SeqCst), 0);
        let last_update = sink.updates.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last_update.0, AppStatus::Error);
        assert_eq!(last_update.3.as_deref(), Some("Limite 429 (aguarde ~5s)"));

        let _ = fs::remove_dir_all(cfg_path.parent().unwrap());
    }
}
