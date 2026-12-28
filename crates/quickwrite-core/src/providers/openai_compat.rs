//! Generic OpenAI-compatible HTTP/HTTPS provider (`/chat/completions`).
//!
//! Works with Groq, OpenRouter, OpenAI, or any OpenAI-compatible server while enforcing:
//! - one-time privacy acknowledgement (`privacy_acknowledged = true`);
//! - API key loaded strictly via `SecretStore` (GNOME Keyring in production);
//! - HTTPS for all remote hosts (loopback HTTP allowed for localhost/127.0.0.1/::1);
//! - no HTTP redirects (prevents leaking `Authorization: Bearer` tokens);
//! - fail-fast error handling (0 automatic retries) with sanitized errors.

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::config::{ProviderConfig, is_remote_url, validate_url_policy};
use crate::core::Operation;
use crate::providers::prompts::{default_temperature, system_prompt, wrap_user_text};
use crate::providers::{AiProvider, BoxFuture, ProviderError, TransformRequest, TransformResponse};
use crate::secrets::{PROVIDER_API_KEY_NAME, SecretError, SecretStore};

#[derive(Debug, Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: [ChatMessage<'a>; 2],
    temperature: f32,
}

#[derive(Debug, Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    #[serde(default)]
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatChoiceMessage {
    #[serde(default)]
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ModelsListResponse {
    #[serde(default)]
    data: Vec<ModelListEntry>,
}

#[derive(Debug, Deserialize)]
struct ModelListEntry {
    id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub model_id: String,
    pub latency_ms: u64,
    pub sample_ok: bool,
}

struct EphemeralSecretStore {
    api_key: String,
}

impl SecretStore for EphemeralSecretStore {
    fn set_secret<'a>(
        &'a self,
        _key: &'a str,
        _value: &'a str,
    ) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async {
            Err(SecretError::Backend(
                "ephemeral store is read-only".to_owned(),
            ))
        })
    }

    fn get_secret<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, SecretError>> {
        let matched = key == PROVIDER_API_KEY_NAME;
        let val = self.api_key.clone();
        Box::pin(async move { Ok(if matched { Some(val) } else { None }) })
    }

    fn delete_secret<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async {
            Err(SecretError::Backend(
                "ephemeral store is read-only".to_owned(),
            ))
        })
    }
}

fn map_error_status(status: StatusCode, headers: &reqwest::header::HeaderMap) -> ProviderError {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ProviderError::AuthFailed {
            status: status.as_u16(),
        },
        StatusCode::NOT_FOUND => ProviderError::ModelNotFound,
        StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited {
            retry_after_secs: headers
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok()),
        },
        s if s.is_client_error() => ProviderError::BadRequest { status: s.as_u16() },
        s if s.is_server_error() => ProviderError::ServerError { status: s.as_u16() },
        other => ProviderError::InvalidResponse {
            reason: format!("unexpected HTTP status {}", other.as_u16()),
        },
    }
}

fn build_http_client() -> Result<reqwest::Client, ProviderError> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("QuickWrite/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| ProviderError::InvalidConfig(format!("HTTP client init failed: {err}")))
}

/// Fetches the sorted list of model IDs exposed by `GET <base_url>/models` (0 inference tokens).
pub async fn fetch_available_models(
    base_url: &str,
    api_key: &str,
    timeout_ms: u64,
) -> Result<Vec<String>, ProviderError> {
    let trimmed_url = base_url.trim();
    validate_url_policy(trimmed_url, true)
        .map_err(|err| ProviderError::InvalidConfig(err.to_string()))?;

    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return Err(ProviderError::MissingApiKey);
    }

    let endpoint = format!("{}/models", trimmed_url.trim_end_matches('/'));
    let client = build_http_client()?;

    let call = async {
        let response = client
            .get(&endpoint)
            .bearer_auth(trimmed_key)
            .send()
            .await
            .map_err(|err| OpenAiCompatProvider::classify_reqwest_error(&err))?;

        let status = response.status();
        if !status.is_success() {
            return Err(map_error_status(status, response.headers()));
        }

        let parsed: ModelsListResponse = response
            .json()
            .await
            .map_err(|err| OpenAiCompatProvider::classify_reqwest_error(&err))?;

        let mut ids: Vec<String> = parsed
            .data
            .into_iter()
            .map(|entry| entry.id.trim().to_owned())
            .filter(|id| !id.is_empty())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    };

    match tokio::time::timeout(Duration::from_millis(timeout_ms), call).await {
        Ok(res) => res,
        Err(_) => Err(ProviderError::Timeout { timeout_ms }),
    }
}

/// Performs an explicit user-triggered connection test against `/chat/completions` using a minimal
/// non-sensitive sample (`"Olá mundo"`) to verify HTTPS, credentials, model ID, and real latency.
pub async fn test_provider_connection(
    mut config: ProviderConfig,
    api_key: &str,
    timeout_ms: u64,
) -> Result<ConnectionTestResult, ProviderError> {
    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return Err(ProviderError::MissingApiKey);
    }

    // User explicitly pressed "Testar conexão" in Settings.
    config.privacy_acknowledged = true;
    let store: Arc<dyn SecretStore> = Arc::new(EphemeralSecretStore {
        api_key: trimmed_key.to_owned(),
    });
    let provider = OpenAiCompatProvider::new(config, store)?;

    let response = provider
        .transform(TransformRequest {
            operation: Operation::TranslatePtEn,
            masked_text: "Olá mundo".to_owned(),
            placeholder_prefix: "QW".to_owned(),
            timeout_ms,
            cancel_token: CancellationToken::new(),
        })
        .await?;

    Ok(ConnectionTestResult {
        model_id: response.model_id,
        latency_ms: response.latency_ms,
        sample_ok: !response.output_text.trim().is_empty(),
    })
}

pub struct OpenAiCompatProvider {
    config: ProviderConfig,
    provider_id: String,
    endpoint_url: String,
    remote: bool,
    secret_store: Arc<dyn SecretStore>,
    client: reqwest::Client,
}

impl OpenAiCompatProvider {
    pub fn new(
        config: ProviderConfig,
        secret_store: Arc<dyn SecretStore>,
    ) -> Result<Self, ProviderError> {
        let base_url = config.base_url.trim();
        validate_url_policy(base_url, true)
            .map_err(|err| ProviderError::InvalidConfig(err.to_string()))?;

        let endpoint_url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
        let remote = is_remote_url(base_url);

        let provider_id = {
            let trimmed = config.name.trim();
            if trimmed.is_empty() {
                "openai_compat".to_owned()
            } else {
                trimmed.to_lowercase()
            }
        };

        let client = build_http_client()?;

        Ok(Self {
            config,
            provider_id,
            endpoint_url,
            remote,
            secret_store,
            client,
        })
    }

    fn classify_reqwest_error(err: &reqwest::Error) -> ProviderError {
        if err.is_timeout() {
            ProviderError::Network { kind: "timeout" }
        } else if err.is_connect() {
            ProviderError::Network {
                kind: "connection_failed",
            }
        } else if err.is_decode() {
            ProviderError::InvalidResponse {
                reason: "malformed JSON payload".to_owned(),
            }
        } else if err.is_body() {
            ProviderError::Network {
                kind: "body_read_failed",
            }
        } else {
            ProviderError::Network {
                kind: "transport_error",
            }
        }
    }

    async fn execute_http_call(
        &self,
        api_key: &str,
        request: &TransformRequest,
    ) -> Result<String, ProviderError> {
        let sys_prompt = system_prompt(request.operation, &request.placeholder_prefix);
        let user_content = wrap_user_text(&request.masked_text);

        let body = ChatCompletionRequest {
            model: self.config.model.trim(),
            messages: [
                ChatMessage {
                    role: "system",
                    content: &sys_prompt,
                },
                ChatMessage {
                    role: "user",
                    content: &user_content,
                },
            ],
            temperature: default_temperature(request.operation),
        };

        let response = self
            .client
            .post(&self.endpoint_url)
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
            .map_err(|err| Self::classify_reqwest_error(&err))?;

        let status = response.status();
        if !status.is_success() {
            return Err(map_error_status(status, response.headers()));
        }

        let payload: ChatCompletionResponse = response
            .json()
            .await
            .map_err(|err| Self::classify_reqwest_error(&err))?;

        let choice =
            payload
                .choices
                .into_iter()
                .next()
                .ok_or_else(|| ProviderError::InvalidResponse {
                    reason: "missing choices in response".to_owned(),
                })?;

        if choice.finish_reason.as_deref() == Some("length") {
            return Err(ProviderError::InvalidResponse {
                reason: "response truncated due to token limit".to_owned(),
            });
        }

        let content = choice
            .message
            .content
            .ok_or_else(|| ProviderError::InvalidResponse {
                reason: "null message content".to_owned(),
            })?;

        if content.trim().is_empty() {
            return Err(ProviderError::InvalidResponse {
                reason: "empty message content".to_owned(),
            });
        }

        Ok(content)
    }
}

impl AiProvider for OpenAiCompatProvider {
    fn id(&self) -> &str {
        &self.provider_id
    }

    fn model(&self) -> &str {
        self.config.model.trim()
    }

    fn is_remote(&self) -> bool {
        self.remote
    }

    fn transform<'a>(
        &'a self,
        request: TransformRequest,
    ) -> BoxFuture<'a, Result<TransformResponse, ProviderError>> {
        Box::pin(async move {
            if request.cancel_token.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            if !self.config.privacy_acknowledged {
                return Err(ProviderError::PrivacyNotAcknowledged);
            }
            if self.config.model.trim().is_empty() {
                return Err(ProviderError::InvalidConfig(
                    "provider model cannot be empty".to_owned(),
                ));
            }
            validate_url_policy(self.config.base_url.trim(), true)
                .map_err(|err| ProviderError::InvalidConfig(err.to_string()))?;

            let api_key = self
                .secret_store
                .get_secret(PROVIDER_API_KEY_NAME)
                .await
                .map_err(|err| ProviderError::SecretStore(err.to_string()))?
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .ok_or(ProviderError::MissingApiKey)?;

            let started = Instant::now();
            let timeout_dur = Duration::from_millis(request.timeout_ms);

            let output_text = tokio::select! {
                biased;
                _ = request.cancel_token.cancelled() => {
                    return Err(ProviderError::Cancelled);
                }
                res = tokio::time::timeout(timeout_dur, self.execute_http_call(&api_key, &request)) => {
                    match res {
                        Ok(inner) => inner?,
                        Err(_) => return Err(ProviderError::Timeout { timeout_ms: request.timeout_ms }),
                    }
                }
            };

            let latency_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;

            Ok(TransformResponse {
                output_text,
                latency_ms,
                provider_id: self.provider_id.clone(),
                model_id: self.config.model.trim().to_owned(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_util::sync::CancellationToken;

    use crate::config::ProviderKind;
    use crate::core::Operation;
    use crate::secrets::InMemorySecretStore;

    struct MockHttpReply {
        status_line: &'static str,
        extra_headers: &'static str,
        body: String,
        delay_ms: u64,
    }

    struct CapturedRequest {
        request_line: String,
        headers_lower: String,
        body: String,
    }

    async fn spawn_mock_server(
        reply: MockHttpReply,
    ) -> (
        String,
        Arc<AtomicUsize>,
        tokio::sync::oneshot::Receiver<CapturedRequest>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);
        let (tx, rx) = tokio::sync::oneshot::channel();

        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            hits_bg.fetch_add(1, Ordering::SeqCst);

            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let header_end = loop {
                let n = stream.read(&mut tmp).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };

            let headers_str = String::from_utf8_lossy(&buf[..header_end]).into_owned();
            let content_length = headers_str
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);

            while buf.len() < header_end + content_length {
                let n = stream.read(&mut tmp).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }

            let request_line = headers_str.lines().next().unwrap_or("").to_owned();
            let body = String::from_utf8_lossy(&buf[header_end..]).into_owned();
            let _ = tx.send(CapturedRequest {
                request_line,
                headers_lower: headers_str.to_ascii_lowercase(),
                body,
            });

            if reply.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(reply.delay_ms)).await;
            }

            let response = format!(
                "HTTP/1.1 {}\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.status_line,
                reply.extra_headers,
                reply.body.len(),
                reply.body
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        });

        (format!("http://{addr}/openai/v1"), hits, rx)
    }

    async fn secret_store_with_key(key: Option<&str>) -> Arc<dyn SecretStore> {
        let store = Arc::new(InMemorySecretStore::default());
        if let Some(k) = key {
            store.set_secret(PROVIDER_API_KEY_NAME, k).await.unwrap();
        }
        store
    }

    fn test_config(base_url: String, privacy_acknowledged: bool) -> ProviderConfig {
        ProviderConfig {
            kind: ProviderKind::OpenAiCompat,
            name: "Groq".to_owned(),
            base_url,
            model: "llama-3.3-70b-versatile".to_owned(),
            privacy_acknowledged,
        }
    }

    fn test_request(operation: Operation, text: &str, timeout_ms: u64) -> TransformRequest {
        TransformRequest {
            operation,
            masked_text: text.to_owned(),
            placeholder_prefix: "QW".to_owned(),
            timeout_ms,
            cancel_token: CancellationToken::new(),
        }
    }

    #[tokio::test]
    async fn blocks_insecure_remote_http_url_at_construction() {
        let store = secret_store_with_key(Some("gsk_secret")).await;
        let cfg = test_config("http://api.groq.com/openai/v1".to_owned(), true);
        let err = OpenAiCompatProvider::new(cfg, store).err().unwrap();
        assert!(matches!(err, ProviderError::InvalidConfig(_)));
    }

    #[tokio::test]
    async fn blocks_without_privacy_consent_or_api_key_without_network_call() {
        let (base_url, hits, _rx) = spawn_mock_server(MockHttpReply {
            status_line: "200 OK",
            extra_headers: "",
            body: r#"{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}"#.to_owned(),
            delay_ms: 0,
        })
        .await;

        let store_with_key = secret_store_with_key(Some("gsk_test_123")).await;
        let provider_no_consent =
            OpenAiCompatProvider::new(test_config(base_url.clone(), false), store_with_key)
                .unwrap();
        let err = provider_no_consent
            .transform(test_request(Operation::TranslatePtEn, "olá", 5_000))
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::PrivacyNotAcknowledged));
        assert_eq!(hits.load(Ordering::SeqCst), 0);

        let empty_store = secret_store_with_key(None).await;
        let provider_no_key =
            OpenAiCompatProvider::new(test_config(base_url, true), empty_store).unwrap();
        let err = provider_no_key
            .transform(test_request(Operation::TranslatePtEn, "olá", 5_000))
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::MissingApiKey));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn sends_openai_compat_chat_completion_and_parses_response() {
        let (base_url, hits, rx) = spawn_mock_server(MockHttpReply {
            status_line: "200 OK",
            extra_headers: "",
            body: r#"{"choices":[{"message":{"content":"Fix the race condition in `handle_event`."},"finish_reason":"stop"}]}"#.to_owned(),
            delay_ms: 0,
        })
        .await;

        let store = secret_store_with_key(Some("gsk_live_secret_xyz")).await;
        let provider = OpenAiCompatProvider::new(test_config(base_url, true), store).unwrap();
        assert_eq!(provider.id(), "groq");
        assert!(!provider.is_remote());

        let resp = provider
            .transform(test_request(
                Operation::TranslatePtEn,
                "Corrija a race condition em `handle_event`.",
                5_000,
            ))
            .await
            .unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            resp.output_text,
            "Fix the race condition in `handle_event`."
        );
        assert_eq!(resp.provider_id, "groq");
        assert_eq!(resp.model_id, "llama-3.3-70b-versatile");

        let captured = rx.await.unwrap();
        assert!(
            captured
                .request_line
                .starts_with("POST /openai/v1/chat/completions ")
        );
        assert!(
            captured
                .headers_lower
                .contains("authorization: bearer gsk_live_secret_xyz")
        );
        let req_json: serde_json::Value = serde_json::from_str(&captured.body).unwrap();
        assert_eq!(req_json["model"], "llama-3.3-70b-versatile");
        assert_eq!(req_json["messages"][0]["role"], "system");
        assert_eq!(req_json["messages"][1]["role"], "user");
        assert!(
            req_json["messages"][1]["content"]
                .as_str()
                .unwrap()
                .contains("<text>\nCorrija a race condition em `handle_event`.\n</text>")
        );
    }

    #[tokio::test]
    async fn handles_http_errors_fail_fast_without_leaking_secrets_or_body() {
        let cases = [
            (
                "401 Unauthorized",
                "",
                r#"{"error":{"message":"invalid gsk_super_secret"}}"#,
                "auth_failed",
            ),
            (
                "429 Too Many Requests",
                "Retry-After: 12\r\n",
                r#"{"error":{"message":"rate limit reached"}}"#,
                "rate_limited",
            ),
            (
                "404 Not Found",
                "",
                r#"{"error":"no model"}"#,
                "model_not_found",
            ),
            (
                "500 Internal Server Error",
                "",
                r#"{"error":"user text echoed here"}"#,
                "server_error",
            ),
        ];

        for (status_line, extra_headers, body, expected_kind) in cases {
            let (base_url, hits, _rx) = spawn_mock_server(MockHttpReply {
                status_line,
                extra_headers,
                body: body.to_owned(),
                delay_ms: 0,
            })
            .await;

            let store = secret_store_with_key(Some("gsk_super_secret")).await;
            let provider = OpenAiCompatProvider::new(test_config(base_url, true), store).unwrap();
            let err = provider
                .transform(test_request(Operation::FixPt, "texto secreto", 5_000))
                .await
                .unwrap_err();

            assert_eq!(
                hits.load(Ordering::SeqCst),
                1,
                "must be fail-fast (0 retries)"
            );
            assert_eq!(err.error_kind(), expected_kind);
            let msg = err.to_string();
            assert!(!msg.contains("gsk_super_secret"));
            assert!(!msg.contains("user text echoed here"));
            if expected_kind == "rate_limited" {
                assert!(msg.contains("12s"));
            }
        }
    }

    #[tokio::test]
    async fn rejects_invalid_json_null_content_and_truncated_output() {
        let bad_bodies = [
            "not valid json",
            r#"{"choices":[]}"#,
            r#"{"choices":[{"message":{"content":null},"finish_reason":"stop"}]}"#,
            r#"{"choices":[{"message":{"content":"   "},"finish_reason":"stop"}]}"#,
            r#"{"choices":[{"message":{"content":"partial"},"finish_reason":"length"}]}"#,
        ];

        for body in bad_bodies {
            let (base_url, _, _rx) = spawn_mock_server(MockHttpReply {
                status_line: "200 OK",
                extra_headers: "",
                body: body.to_owned(),
                delay_ms: 0,
            })
            .await;

            let store = secret_store_with_key(Some("gsk_key")).await;
            let provider = OpenAiCompatProvider::new(test_config(base_url, true), store).unwrap();
            let err = provider
                .transform(test_request(
                    Operation::ImprovePrompt,
                    "melhore isso",
                    5_000,
                ))
                .await
                .unwrap_err();
            assert_eq!(err.error_kind(), "invalid_response");
        }
    }

    #[tokio::test]
    async fn enforces_timeout_and_cooperative_cancellation() {
        let (base_url, _, _rx) = spawn_mock_server(MockHttpReply {
            status_line: "200 OK",
            extra_headers: "",
            body: r#"{"choices":[{"message":{"content":"late"},"finish_reason":"stop"}]}"#
                .to_owned(),
            delay_ms: 500,
        })
        .await;
        let store = secret_store_with_key(Some("gsk_key")).await;
        let provider = OpenAiCompatProvider::new(test_config(base_url, true), store).unwrap();
        let err = provider
            .transform(test_request(Operation::TranslatePtEn, "lento", 60))
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::Timeout { timeout_ms: 60 }));

        let (base_url_cancel, _, _rx2) = spawn_mock_server(MockHttpReply {
            status_line: "200 OK",
            extra_headers: "",
            body: r#"{"choices":[{"message":{"content":"late"},"finish_reason":"stop"}]}"#
                .to_owned(),
            delay_ms: 500,
        })
        .await;
        let store2 = secret_store_with_key(Some("gsk_key")).await;
        let provider2 =
            OpenAiCompatProvider::new(test_config(base_url_cancel, true), store2).unwrap();
        let cancel_token = CancellationToken::new();
        let cancel_bg = cancel_token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            cancel_bg.cancel();
        });
        let req = TransformRequest {
            operation: Operation::TranslatePtEn,
            masked_text: "cancelar".to_owned(),
            placeholder_prefix: "QW".to_owned(),
            timeout_ms: 5_000,
            cancel_token,
        };
        let err = provider2.transform(req).await.unwrap_err();
        assert!(matches!(err, ProviderError::Cancelled));
    }

    #[tokio::test]
    async fn fetches_models_and_runs_connection_test_against_mock() {
        let (base_url, _, rx) = spawn_mock_server(MockHttpReply {
            status_line: "200 OK",
            extra_headers: "",
            body: r#"{"data":[{"id":"qwen/qwen3.8-27b"},{"id":"openai/gpt-oss-120b"},{"id":"openai/gpt-oss-120b"}]}"#
                .to_owned(),
            delay_ms: 0,
        })
        .await;

        let models = fetch_available_models(&base_url, "gsk_models_key", 5_000)
            .await
            .unwrap();
        assert_eq!(models, vec!["openai/gpt-oss-120b", "qwen/qwen3.8-27b"]);
        let captured = rx.await.unwrap();
        assert!(captured.request_line.starts_with("GET /openai/v1/models "));
        assert!(
            captured
                .headers_lower
                .contains("authorization: bearer gsk_models_key")
        );

        let err = fetch_available_models("http://api.groq.com/openai/v1", "gsk_k", 5_000)
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::InvalidConfig(_)));

        let (conn_url, _, _rx2) = spawn_mock_server(MockHttpReply {
            status_line: "200 OK",
            extra_headers: "",
            body: r#"{"choices":[{"message":{"content":"Hello world"},"finish_reason":"stop"}]}"#
                .to_owned(),
            delay_ms: 0,
        })
        .await;
        let result = test_provider_connection(test_config(conn_url, false), "gsk_conn_key", 5_000)
            .await
            .unwrap();
        assert!(result.sample_ok);
        assert_eq!(result.model_id, "llama-3.3-70b-versatile");
    }
}
