//! AI provider abstraction (Phase 3 will implement `OllamaProvider` and `OpenAiCompatProvider`).

use std::future::Future;
use std::pin::Pin;

use crate::core::Operation;

#[allow(dead_code)]
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransformRequest {
    pub operation: Operation,
    pub masked_text: String,
    pub timeout_ms: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransformResponse {
    pub output_text: String,
    pub latency_ms: u64,
    pub provider_id: String,
    pub model_id: String,
}

#[allow(dead_code)]
pub trait AiProvider: Send + Sync {
    fn id(&self) -> &str;
    fn is_remote(&self) -> bool;
    fn transform<'a>(
        &'a self,
        request: TransformRequest,
    ) -> BoxFuture<'a, Result<TransformResponse, String>>;
}
