//! End-to-end pure transformation pipeline tying deterministic text masking (`text`)
//! to any `AiProvider` implementation (`providers`).

use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::core::Operation;
use crate::providers::{AiProvider, ProviderError, TransformRequest};
use crate::text::{TextError, prepare_input, validate_and_restore};

#[derive(Debug, Error)]
pub enum PipelineError {
    #[error(transparent)]
    Text(#[from] TextError),
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

impl PipelineError {
    pub fn error_kind(&self) -> &'static str {
        match self {
            PipelineError::Text(TextError::EmptyInput) => "empty_input",
            PipelineError::Text(TextError::ExceedsMaxChars { .. }) => "exceeds_max_chars",
            PipelineError::Text(TextError::EmptyOutput) => "empty_output",
            PipelineError::Text(TextError::CorruptedPlaceholder { .. }) => "corrupted_placeholder",
            PipelineError::Text(TextError::MalformedPlaceholderMarker) => "malformed_placeholder",
            PipelineError::Text(TextError::CorruptedInlineCode { .. }) => "corrupted_inline_code",
            PipelineError::Provider(err) => err.error_kind(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineResult {
    pub output_text: String,
    pub latency_ms: u64,
    pub provider_id: String,
    pub model_id: String,
    pub input_chars: usize,
    pub output_chars: usize,
    pub short_circuited: bool,
}

/// Runs the complete safe text transformation pipeline:
/// 1. Enforces `max_chars` and masks fenced code blocks + URLs byte-for-byte;
/// 2. Short-circuits with 0 API calls when the selection contains no prose outside code/URLs;
/// 3. Calls `provider.transform(...)` with cooperative timeout & cancellation;
/// 4. Validates all placeholders and `inline code` spans and restores original code/URLs.
pub async fn run_transform_pipeline(
    provider: &dyn AiProvider,
    operation: Operation,
    raw_input: &str,
    max_chars: usize,
    timeout_ms: u64,
    cancel_token: CancellationToken,
) -> Result<PipelineResult, PipelineError> {
    let payload = prepare_input(raw_input, max_chars)?;

    if !payload.has_prose_to_transform() {
        let output_chars = payload.original_text.chars().count();
        return Ok(PipelineResult {
            output_text: payload.original_text,
            latency_ms: 0,
            provider_id: provider.id().to_owned(),
            model_id: provider.model().to_owned(),
            input_chars: payload.input_chars,
            output_chars,
            short_circuited: true,
        });
    }

    let request = TransformRequest {
        operation,
        masked_text: payload.masked_text.clone(),
        placeholder_prefix: payload.placeholder_prefix.clone(),
        timeout_ms,
        cancel_token,
    };

    let response = provider.transform(request).await?;
    let restored = validate_and_restore(&payload, &response.output_text)?;
    let output_chars = restored.chars().count();

    Ok(PipelineResult {
        output_text: restored,
        latency_ms: response.latency_ms,
        provider_id: response.provider_id,
        model_id: response.model_id,
        input_chars: payload.input_chars,
        output_chars,
        short_circuited: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::providers::{BoxFuture, TransformResponse};

    struct StubProvider {
        calls: AtomicUsize,
        canned_output: String,
    }

    impl StubProvider {
        fn new(canned_output: &str) -> Self {
            Self {
                calls: AtomicUsize::new(0),
                canned_output: canned_output.to_owned(),
            }
        }
    }

    impl AiProvider for StubProvider {
        fn id(&self) -> &str {
            "stub"
        }

        fn model(&self) -> &str {
            "stub-model"
        }

        fn is_remote(&self) -> bool {
            false
        }

        fn transform<'a>(
            &'a self,
            _request: TransformRequest,
        ) -> BoxFuture<'a, Result<TransformResponse, ProviderError>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let output_text = self.canned_output.clone();
            Box::pin(async move {
                Ok(TransformResponse {
                    output_text,
                    latency_ms: 42,
                    provider_id: "stub".to_owned(),
                    model_id: "stub-model".to_owned(),
                })
            })
        }
    }

    #[tokio::test]
    async fn restores_masked_blocks_and_urls_end_to_end() {
        let input = "Confira https://docs.rs/reqwest e `cargo test`:\n```rs\nfn ok() {}\n```";
        let provider = StubProvider::new("Check [[QW_URL_0]] and `cargo test`:\n[[QW_BLOCK_0]]");

        let result = run_transform_pipeline(
            &provider,
            Operation::TranslatePtEn,
            input,
            8_000,
            15_000,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert!(!result.short_circuited);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            result.output_text,
            "Check https://docs.rs/reqwest and `cargo test`:\n```rs\nfn ok() {}\n```"
        );
    }

    #[tokio::test]
    async fn short_circuits_when_input_has_only_code_or_url() {
        let input = "```sh\ncargo fmt --check\n```";
        let provider = StubProvider::new("should never be called");

        let result = run_transform_pipeline(
            &provider,
            Operation::TranslatePtEn,
            input,
            8_000,
            15_000,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert!(result.short_circuited);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
        assert_eq!(result.output_text, input);
    }

    #[tokio::test]
    async fn aborts_when_model_corrupts_placeholder_or_inline_code() {
        let input = "Rode `cargo test` depois de ver https://example.com.";
        let bad_placeholder = StubProvider::new("Run `cargo test` after checking the link.");
        let err = run_transform_pipeline(
            &bad_placeholder,
            Operation::TranslatePtEn,
            input,
            8_000,
            15_000,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
        assert_eq!(err.error_kind(), "corrupted_placeholder");

        let bad_inline = StubProvider::new("Run `cargo build` after checking [[QW_URL_0]].");
        let err = run_transform_pipeline(
            &bad_inline,
            Operation::TranslatePtEn,
            input,
            8_000,
            15_000,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
        assert_eq!(err.error_kind(), "corrupted_inline_code");
    }

    #[test]
    fn benchmark_fixture_suite_is_valid_and_covers_all_operations() {
        use std::collections::{HashMap, HashSet};

        #[derive(serde::Deserialize)]
        struct FixtureCase {
            id: String,
            operation: Operation,
            input: String,
        }

        let raw = include_str!("../../benchmarks/cases.json");
        let cases: Vec<FixtureCase> = serde_json::from_str(raw).unwrap();
        assert!(cases.len() >= 15, "AC-11 requires >= 15 benchmark cases");

        let mut ids = HashSet::new();
        let mut counts: HashMap<&'static str, usize> = HashMap::new();
        for case in &cases {
            assert!(
                ids.insert(case.id.as_str()),
                "duplicate case id {}",
                case.id
            );
            *counts.entry(case.operation.as_id()).or_insert(0) += 1;

            let payload = prepare_input(&case.input, crate::config::DEFAULT_MAX_CHARS).unwrap();
            assert!(payload.has_prose_to_transform());
            let restored = validate_and_restore(&payload, &payload.masked_text).unwrap();
            assert_eq!(restored, case.input);
        }

        assert!(*counts.get("translate-pt-en").unwrap_or(&0) >= 5);
        assert!(*counts.get("fix-pt").unwrap_or(&0) >= 5);
        assert!(*counts.get("improve-prompt").unwrap_or(&0) >= 5);
    }
}
