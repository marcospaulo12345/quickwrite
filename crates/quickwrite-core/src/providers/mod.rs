//! AI provider abstraction, surgical operation prompts, OpenAI-compatible HTTP provider,
//! and integrated masking + transformation pipeline (Phase 3).

pub mod openai_compat;
pub mod pipeline;
pub mod prompts;

use std::future::Future;
use std::pin::Pin;

use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::core::Operation;

pub use openai_compat::{
    ConnectionTestResult, OpenAiCompatProvider, fetch_available_models, test_provider_connection,
};
pub use pipeline::{PipelineError, PipelineResult, run_transform_pipeline};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub struct TransformRequest {
    pub operation: Operation,
    pub masked_text: String,
    pub placeholder_prefix: String,
    pub timeout_ms: u64,
    pub cancel_token: CancellationToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransformResponse {
    pub output_text: String,
    pub latency_ms: u64,
    pub provider_id: String,
    pub model_id: String,
}

fn retry_after_hint(secs: Option<u64>) -> String {
    match secs {
        Some(s) => format!(" (aguarde ~{s}s)"),
        None => String::new(),
    }
}

/// Sanitized, strongly typed provider errors.
///
/// By construction, no variant carries user input text, model output text, HTTP response bodies,
/// or API credentials.
#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("privacidade ainda não confirmada nas configurações (nenhum dado foi enviado)")]
    PrivacyNotAcknowledged,
    #[error("chave de API não configurada no GNOME Keyring")]
    MissingApiKey,
    #[error("configuração do provedor inválida: {0}")]
    InvalidConfig(String),
    #[error("operação cancelada")]
    Cancelled,
    #[error("tempo limite excedido após {timeout_ms} ms")]
    Timeout { timeout_ms: u64 },
    #[error("falha de autenticação na API (HTTP {status}): verifique sua chave no GNOME Keyring")]
    AuthFailed { status: u16 },
    #[error("limite de requisições da API atingido (HTTP 429){}", retry_after_hint(*.retry_after_secs))]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("modelo ou endpoint não encontrado (HTTP 404): verifique o nome do modelo e a URL")]
    ModelNotFound,
    #[error("requisição rejeitada pela API (HTTP {status})")]
    BadRequest { status: u16 },
    #[error("erro temporário no servidor da API (HTTP {status})")]
    ServerError { status: u16 },
    #[error("falha de conexão com a API ({kind})")]
    Network { kind: &'static str },
    #[error("resposta inválida da API: {reason}")]
    InvalidResponse { reason: String },
    #[error("falha ao ler credencial no GNOME Keyring: {0}")]
    SecretStore(String),
}

impl ProviderError {
    /// Stable metadata-only classification suitable for `AuditEvent.error_kind`.
    pub fn error_kind(&self) -> &'static str {
        match self {
            ProviderError::PrivacyNotAcknowledged => "privacy_not_acknowledged",
            ProviderError::MissingApiKey => "missing_api_key",
            ProviderError::InvalidConfig(_) => "invalid_config",
            ProviderError::Cancelled => "cancelled",
            ProviderError::Timeout { .. } => "timeout",
            ProviderError::AuthFailed { .. } => "auth_failed",
            ProviderError::RateLimited { .. } => "rate_limited",
            ProviderError::ModelNotFound => "model_not_found",
            ProviderError::BadRequest { .. } => "bad_request",
            ProviderError::ServerError { .. } => "server_error",
            ProviderError::Network { .. } => "network",
            ProviderError::InvalidResponse { .. } => "invalid_response",
            ProviderError::SecretStore(_) => "secret_store",
        }
    }
}

pub trait AiProvider: Send + Sync {
    fn id(&self) -> &str;
    fn model(&self) -> &str;
    fn is_remote(&self) -> bool;
    fn transform<'a>(
        &'a self,
        request: TransformRequest,
    ) -> BoxFuture<'a, Result<TransformResponse, ProviderError>>;
}
