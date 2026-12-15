//! Live HTTP `/models` discovery and single-model metadata resolution.
//!
//! What this file does:
//! - Fetches available models from a provider's live `/models` endpoint as soon as a user
//!   supplies an API key / base URL (`discover_models`).
//! - Fetches detailed metadata (such as `context_window`, `max_output_tokens`, `supports_vision`,
//!   `supports_video`, `supports_reasoning`) directly from the provider when a user selects
//!   a model (`fetch_model_metadata`).
//! - **Provider-First Metadata Rule:** Always prefers metadata returned by the live provider API;
//!   falls back to `providers::catalog` (`data/models.json`) **only** for fields the provider
//!   does not send (or when the provider lacks a per-model metadata endpoint).
//!
//! How it connects:
//! - Uses `providers::credentials` and `providers::provider` base URLs; exposed via `operon-bridge`
//!   (`provider.discover` / model selection resolution) and `session::runner`.

use serde_json::Value;

use crate::error::{OperonError, Result};

use super::catalog::{format_model_label, infer_supports_reasoning, lookup_model_spec};
use super::credentials::ApiCredentials;
use super::model::{
    DEFAULT_FALLBACK_CONTEXT_WINDOW, DEFAULT_FALLBACK_MAX_OUTPUT_TOKENS, ModelCatalogEntry,
    ModelConfig, ModelSpec,
};
use super::provider::{Provider, WireFamily};

/// Reusable HTTP client wrapper for provider `/models` discovery, metadata resolution,
/// and long-lived SSE streaming turns.
///
/// Separates short-timeout metadata/search HTTP calls (`20s` total request cap) from
/// SSE chat streaming calls (no total wall-clock cap; relies on connect + idle timeouts),
/// plus an HTTP/1.1 fallback client for providers/proxies that drop HTTP/2 streams.
///
/// Keeps `reqwest` encapsulated inside `operon-rs` so `operon-bridge` holds zero
/// direct HTTP client dependencies.
#[derive(Debug, Clone)]
pub struct ProviderHttpClient {
    /// Short-lived metadata, `/models`, and web-tool requests (`20s` total request cap).
    metadata_client: reqwest::Client,
    /// Long-lived SSE chat streaming client (no total request timeout).
    streaming_client: reqwest::Client,
    /// HTTP/1.1-only SSE fallback client used when an HTTP/2 stream resets before output.
    streaming_http1_client: reqwest::Client,
}

impl Default for ProviderHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Builds a `reqwest::ClientBuilder` configured safely for the current target OS.
///
/// On Android, `reqwest`'s default `rustls-platform-verifier` backend panics unless an
/// external Kotlin/JNI verifier hook is initialized, so we supply `webpki-roots`
/// directly via `tls_backend_preconfigured`.
pub(crate) fn reqwest_client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();

    #[cfg(target_os = "android")]
    let builder = {
        let mut root_store = rustls::RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut tls_config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("default TLS protocol versions are valid")
            .with_root_certificates(root_store)
            .with_no_client_auth();
        // Match reqwest's default ALPN list (`http2` + `http/1.1`).
        tls_config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        builder.tls_backend_preconfigured(tls_config)
    };

    builder
}

impl ProviderHttpClient {
    /// Creates pooled rustls HTTP clients for short metadata requests and long SSE streams.
    #[must_use]
    pub fn new() -> Self {
        let metadata_client = reqwest_client_builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        // SSE streaming turns can legitimately take minutes (long reasoning + tool payloads);
        // never impose a short total-request `.timeout()` on the stream body.
        let streaming_client = reqwest_client_builder()
            .connect_timeout(std::time::Duration::from_secs(20))
            .tcp_keepalive(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        // Dedicated HTTP/1.1 fallback client for CDNs/proxies that send HTTP/2 RST_STREAM
        // or malformed chunk/compression frames mid-SSE.
        let streaming_http1_client = reqwest_client_builder()
            .http1_only()
            .connect_timeout(std::time::Duration::from_secs(20))
            .tcp_keepalive(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| streaming_client.clone());

        Self {
            metadata_client,
            streaming_client,
            streaming_http1_client,
        }
    }

    /// Returns a reference to the pooled `reqwest::Client` for short metadata / web calls.
    #[must_use]
    pub fn client(&self) -> &reqwest::Client {
        &self.metadata_client
    }

    /// Returns the pooled `reqwest::Client` configured for long-lived SSE streaming turns.
    #[must_use]
    pub fn streaming_client(&self) -> &reqwest::Client {
        &self.streaming_client
    }

    /// Returns the HTTP/1.1-only SSE fallback `reqwest::Client`.
    #[must_use]
    pub fn streaming_http1_client(&self) -> &reqwest::Client {
        &self.streaming_http1_client
    }

    /// Discovers live models for `creds` via `discover_models`.
    pub async fn discover_models(&self, creds: &ApiCredentials) -> Result<Vec<ModelCatalogEntry>> {
        discover_models(&self.metadata_client, creds).await
    }

    /// Fetches live metadata for a single selected `model_id` (falling back to
    /// `data/models.json` only for missing fields).
    pub async fn fetch_model_metadata(
        &self,
        creds: &ApiCredentials,
        model_id: &str,
    ) -> Result<ModelConfig> {
        fetch_model_metadata(&self.metadata_client, creds, model_id).await
    }
}

/// Partial metadata extracted directly from a live provider JSON object.
/// Any `None` field triggers fallback to `data/models.json` (`providers::catalog`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderModelMetadata {
    /// Human-readable display name reported by the provider, if any.
    pub label: Option<String>,
    /// Context window limit reported by the provider, if any.
    pub context_window: Option<u64>,
    /// Max completion/output tokens reported by the provider, if any.
    pub max_output_tokens: Option<u64>,
    /// Vision support flag reported by the provider, if any.
    pub supports_vision: Option<bool>,
    /// Video support flag reported by the provider, if any.
    pub supports_video: Option<bool>,
    /// Reasoning/thinking capability flag reported by the provider, if any.
    pub supports_reasoning: Option<bool>,
}

/// Fetches the available models for `creds` from the provider's live `/models` endpoint.
///
/// Any metadata returned by the provider (context window, modality, display name) takes
/// precedence; missing fields fall back to `data/models.json` via [`merge_with_catalog`].
pub async fn discover_models(
    client: &reqwest::Client,
    creds: &ApiCredentials,
) -> Result<Vec<ModelCatalogEntry>> {
    if creds.provider.requires_api_key() && creds.api_key.is_empty() {
        return Err(OperonError::Validation(format!(
            "provider '{}' requires an API key before discovering models",
            creds.provider.id()
        )));
    }
    if creds.base_url.trim().is_empty() {
        return Err(OperonError::Validation(format!(
            "provider '{}' requires a non-empty base_url",
            creds.provider.id()
        )));
    }

    let url = build_models_list_url(creds);
    let mut req = client.get(&url).header("Accept", "application/json");
    req = apply_auth_headers(req, creds);

    let resp = req.send().await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(OperonError::Provider {
            provider: creds.provider.id().to_string(),
            status: Some(status.as_u16()),
            message: sanitize_error_body(&body),
        });
    }

    let payload: Value = resp.json().await.map_err(|err| OperonError::Provider {
        provider: creds.provider.id().to_string(),
        status: Some(status.as_u16()),
        message: format!("invalid JSON from /models endpoint: {err}"),
    })?;

    let mut entries = match creds.provider.wire_family() {
        WireFamily::Gemini => parse_gemini_models_json(creds.provider, &payload),
        WireFamily::Anthropic => parse_anthropic_models_json(creds.provider, &payload),
        WireFamily::OpenAiCompatible => parse_openai_models_json(creds.provider, &payload),
    };

    entries.sort_by(|a, b| a.id.cmp(&b.id));
    entries.dedup_by(|a, b| a.id == b.id);
    Ok(entries)
}

/// Resolves full [`ModelConfig`] metadata when the user selects `model_id` under `creds`.
///
/// Always queries the provider's live per-model endpoint first (e.g., `/v1beta/models/{id}`,
/// `/v1/models/{id}`, `/models/{id}`, or Ollama `/api/show` when applicable). If the provider
/// endpoint does not exist (HTTP 404/405/501) or omits fields such as `context_window`, only
/// those missing fields fall back to `providers/data/models.json`.
pub async fn fetch_model_metadata(
    client: &reqwest::Client,
    creds: &ApiCredentials,
    model_id: &str,
) -> Result<ModelConfig> {
    let trimmed_id = model_id.trim();
    if trimmed_id.is_empty() {
        return Err(OperonError::Validation(
            "model_id must not be empty".to_string(),
        ));
    }

    let mut live_meta = ProviderModelMetadata::default();

    if !creds.base_url.trim().is_empty()
        && (!creds.provider.requires_api_key() || !creds.api_key.is_empty())
    {
        if let Some(fetched) =
            try_fetch_single_model_from_provider(client, creds, trimmed_id).await?
        {
            live_meta = fetched;
        } else if creds.provider == Provider::Ollama {
            if let Some(ollama_meta) = try_fetch_ollama_show(client, creds, trimmed_id).await? {
                live_meta = ollama_meta;
            }
        }
    }

    Ok(resolve_model_config(creds.provider, trimmed_id, &live_meta))
}

async fn try_fetch_single_model_from_provider(
    client: &reqwest::Client,
    creds: &ApiCredentials,
    model_id: &str,
) -> Result<Option<ProviderModelMetadata>> {
    let url = build_single_model_url(creds, model_id);
    let mut req = client.get(&url).header("Accept", "application/json");
    req = apply_auth_headers(req, creds);

    let resp = match req.send().await {
        Ok(r) => r,
        // Network error when probing single-model metadata falls back cleanly if non-fatal,
        // unless caller wants strict error; propagate transport errors only on auth/5xx?
        // Actually, returning Err on connection failure could break offline/proxy edge cases,
        // so fall back to catalog if unreachable, while surfacing 401/403 auth failures.
        Err(err) => {
            tracing::debug!(
                provider = creds.provider.id(),
                model = model_id,
                "live model metadata request failed, falling back to catalog: {err}"
            );
            return Ok(None);
        }
    };

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        let body = resp.text().await.unwrap_or_default();
        return Err(OperonError::Provider {
            provider: creds.provider.id().to_string(),
            status: Some(status.as_u16()),
            message: sanitize_error_body(&body),
        });
    }

    if !status.is_success() {
        // Many OpenAI-compatible providers omit GET /models/{id}; fall back to models.json.
        return Ok(None);
    }

    let Ok(payload) = resp.json::<Value>().await else {
        return Ok(None);
    };

    let parsed = match creds.provider.wire_family() {
        WireFamily::Gemini => extract_gemini_metadata(&payload),
        WireFamily::Anthropic => extract_anthropic_metadata(&payload),
        WireFamily::OpenAiCompatible => extract_openai_metadata(&payload),
    };
    Ok(Some(parsed))
}

async fn try_fetch_ollama_show(
    client: &reqwest::Client,
    creds: &ApiCredentials,
    model_id: &str,
) -> Result<Option<ProviderModelMetadata>> {
    // Strip `/v1` suffix if user kept the default `http://localhost:11434/v1` base URL.
    let root = creds
        .base_url
        .trim_end_matches('/')
        .strip_suffix("/v1")
        .unwrap_or_else(|| creds.base_url.trim_end_matches('/'));
    let url = format!("{root}/api/show");

    let Ok(resp) = client
        .post(&url)
        .json(&serde_json::json!({ "model": model_id }))
        .send()
        .await
    else {
        return Ok(None);
    };

    if !resp.status().is_success() {
        return Ok(None);
    }

    let Ok(payload) = resp.json::<Value>().await else {
        return Ok(None);
    };

    Ok(Some(extract_ollama_show_metadata(&payload)))
}

fn build_models_list_url(creds: &ApiCredentials) -> String {
    let base = creds.base_url.trim_end_matches('/');
    match creds.provider.wire_family() {
        WireFamily::Gemini => {
            if base.ends_with("/v1beta") {
                format!("{base}/models?pageSize=200")
            } else {
                format!("{base}/v1beta/models?pageSize=200")
            }
        }
        WireFamily::Anthropic => {
            if base.ends_with("/v1") {
                format!("{base}/models?limit=100")
            } else {
                format!("{base}/v1/models?limit=100")
            }
        }
        WireFamily::OpenAiCompatible => format!("{base}/models"),
    }
}

fn build_single_model_url(creds: &ApiCredentials, model_id: &str) -> String {
    let base = creds.base_url.trim_end_matches('/');
    let clean_id = model_id.trim();
    match creds.provider.wire_family() {
        WireFamily::Gemini => {
            let resource = if clean_id.starts_with("models/") {
                clean_id.to_string()
            } else {
                format!("models/{clean_id}")
            };
            if base.ends_with("/v1beta") {
                format!("{base}/{resource}")
            } else {
                format!("{base}/v1beta/{resource}")
            }
        }
        WireFamily::Anthropic => {
            if base.ends_with("/v1") {
                format!("{base}/models/{clean_id}")
            } else {
                format!("{base}/v1/models/{clean_id}")
            }
        }
        WireFamily::OpenAiCompatible => format!("{base}/models/{clean_id}"),
    }
}

fn apply_auth_headers(
    req: reqwest::RequestBuilder,
    creds: &ApiCredentials,
) -> reqwest::RequestBuilder {
    let key = creds.api_key.expose().trim();
    match creds.provider.wire_family() {
        WireFamily::Gemini => {
            if key.is_empty() {
                req
            } else {
                req.header("x-goog-api-key", key)
            }
        }
        WireFamily::Anthropic => {
            let req = req.header("anthropic-version", "2023-06-01");
            if key.is_empty() {
                req
            } else {
                req.header("x-api-key", key)
            }
        }
        WireFamily::OpenAiCompatible => {
            if key.is_empty() {
                req
            } else {
                req.bearer_auth(key)
            }
        }
    }
}

/// Parses an OpenAI-compatible `GET /models` JSON response (`{"data": [...]}`).
#[must_use]
pub fn parse_openai_models_json(provider: Provider, payload: &Value) -> Vec<ModelCatalogEntry> {
    let items = payload
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| payload.get("models").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default();

    items
        .iter()
        .filter_map(|item| {
            let raw_id = item.get("id").and_then(Value::as_str)?.trim();
            if raw_id.is_empty() {
                return None;
            }
            let meta = extract_openai_metadata(item);
            Some(merge_with_catalog(provider, raw_id, &meta))
        })
        .collect()
}

/// Parses an Anthropic `GET /v1/models` JSON response (`{"data": [...]}`).
#[must_use]
pub fn parse_anthropic_models_json(provider: Provider, payload: &Value) -> Vec<ModelCatalogEntry> {
    let items = payload
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    items
        .iter()
        .filter_map(|item| {
            let raw_id = item.get("id").and_then(Value::as_str)?.trim();
            if raw_id.is_empty() {
                return None;
            }
            let meta = extract_anthropic_metadata(item);
            Some(merge_with_catalog(provider, raw_id, &meta))
        })
        .collect()
}

/// Parses a Google Gemini `GET /v1beta/models` JSON response (`{"models": [...]}`).
#[must_use]
pub fn parse_gemini_models_json(provider: Provider, payload: &Value) -> Vec<ModelCatalogEntry> {
    let items = payload
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    items
        .iter()
        .filter_map(|item| {
            let raw_name = item.get("name").and_then(Value::as_str)?.trim();
            if raw_name.is_empty() {
                return None;
            }
            // Only keep models supporting content generation when advertised.
            if let Some(methods) = item
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
            {
                let supports_generate = methods.iter().any(|m| {
                    matches!(
                        m.as_str(),
                        Some("generateContent") | Some("streamGenerateContent")
                    )
                });
                if !supports_generate {
                    return None;
                }
            }
            let clean_id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
            let meta = extract_gemini_metadata(item);
            Some(merge_with_catalog(provider, clean_id, &meta))
        })
        .collect()
}

/// Extracts metadata returned by OpenAI, OpenRouter, Groq, Fireworks, vLLM, etc.
#[must_use]
pub fn extract_openai_metadata(item: &Value) -> ProviderModelMetadata {
    let label = item
        .get("name")
        .or_else(|| item.get("display_name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let context_window = first_positive_u64(
        item,
        &[
            "context_length",
            "context_window",
            "max_context_length",
            "input_token_limit",
        ],
    );

    let max_output_tokens = item
        .get("top_provider")
        .and_then(|tp| tp.get("max_completion_tokens"))
        .and_then(Value::as_u64)
        .filter(|&v| v > 0)
        .or_else(|| {
            first_positive_u64(
                item,
                &["max_output_tokens", "max_completion_tokens", "max_tokens"],
            )
        });

    let input_modalities = item
        .get("architecture")
        .and_then(|a| a.get("input_modalities"))
        .and_then(Value::as_array);
    let modality_str = item
        .get("architecture")
        .and_then(|a| a.get("modality"))
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);

    let supports_vision = item
        .get("supports_vision")
        .and_then(Value::as_bool)
        .or_else(|| {
            input_modalities.map(|arr| {
                arr.iter()
                    .any(|m| m.as_str().is_some_and(|s| s.eq_ignore_ascii_case("image")))
            })
        })
        .or_else(|| {
            modality_str
                .as_deref()
                .map(|m| m.contains("image") || m.contains("vision"))
        });

    let supports_video = item
        .get("supports_video")
        .and_then(Value::as_bool)
        .or_else(|| {
            input_modalities.map(|arr| {
                arr.iter()
                    .any(|m| m.as_str().is_some_and(|s| s.eq_ignore_ascii_case("video")))
            })
        })
        .or_else(|| modality_str.as_deref().map(|m| m.contains("video")));

    let supports_reasoning = item
        .get("supports_reasoning")
        .and_then(Value::as_bool)
        .or_else(|| {
            item.get("supported_parameters")
                .and_then(Value::as_array)
                .map(|params| {
                    params.iter().any(|p| {
                        p.as_str().is_some_and(|s| {
                            s.eq_ignore_ascii_case("reasoning")
                                || s.eq_ignore_ascii_case("include_reasoning")
                        })
                    })
                })
        });

    ProviderModelMetadata {
        label,
        context_window,
        max_output_tokens,
        supports_vision,
        supports_video,
        supports_reasoning,
    }
}

/// Extracts metadata returned by Anthropic `/v1/models`.
#[must_use]
pub fn extract_anthropic_metadata(item: &Value) -> ProviderModelMetadata {
    let label = item
        .get("display_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let context_window = first_positive_u64(
        item,
        &["context_window", "max_input_tokens", "context_length"],
    );
    let max_output_tokens = first_positive_u64(item, &["max_output_tokens", "max_tokens"]);

    ProviderModelMetadata {
        label,
        context_window,
        max_output_tokens,
        supports_vision: item.get("supports_vision").and_then(Value::as_bool),
        supports_video: item.get("supports_video").and_then(Value::as_bool),
        supports_reasoning: item.get("supports_reasoning").and_then(Value::as_bool),
    }
}

/// Extracts metadata returned by Google Gemini `/v1beta/models`.
#[must_use]
pub fn extract_gemini_metadata(item: &Value) -> ProviderModelMetadata {
    let label = item
        .get("displayName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let context_window = first_positive_u64(item, &["inputTokenLimit", "context_window"]);
    let max_output_tokens = first_positive_u64(item, &["outputTokenLimit", "max_output_tokens"]);
    let supports_reasoning = item.get("thinking").and_then(Value::as_bool);

    ProviderModelMetadata {
        label,
        context_window,
        max_output_tokens,
        supports_vision: None,
        supports_video: None,
        supports_reasoning,
    }
}

/// Extracts context length and capabilities from Ollama's `POST /api/show` payload.
#[must_use]
pub fn extract_ollama_show_metadata(payload: &Value) -> ProviderModelMetadata {
    let mut context_window = None;
    if let Some(model_info) = payload.get("model_info").and_then(Value::as_object) {
        for (key, value) in model_info {
            if key.ends_with(".context_length")
                && let Some(ctx) = value.as_u64()
                && ctx > 0
            {
                context_window = Some(ctx);
                break;
            }
        }
    }

    let capabilities = payload.get("capabilities").and_then(Value::as_array);
    let supports_vision = capabilities.map(|arr| {
        arr.iter()
            .any(|c| c.as_str().is_some_and(|s| s.eq_ignore_ascii_case("vision")))
    });
    let supports_reasoning = capabilities.map(|arr| {
        arr.iter().any(|c| {
            c.as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("thinking"))
        })
    });

    ProviderModelMetadata {
        label: None,
        context_window,
        max_output_tokens: None,
        supports_vision,
        supports_video: None,
        supports_reasoning,
    }
}

/// Merges live provider metadata with `data/models.json` fallback only where fields are missing.
#[must_use]
pub fn merge_with_catalog(
    provider: Provider,
    model_id: &str,
    live: &ProviderModelMetadata,
) -> ModelCatalogEntry {
    let config = resolve_model_config(provider, model_id, live);
    let label = live
        .label
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format_model_label(model_id));

    ModelCatalogEntry {
        id: model_id.to_string(),
        label,
        provider: provider.id().to_string(),
        context_window: config.context_window,
        supports_vision: config.supports_vision,
        supports_reasoning: config.supports_reasoning,
    }
}

/// Resolves a complete [`ModelConfig`] preferring `live` provider fields over `models.json`.
#[must_use]
pub fn resolve_model_config(
    provider: Provider,
    model_id: &str,
    live: &ProviderModelMetadata,
) -> ModelConfig {
    let fallback: Option<&ModelSpec> = lookup_model_spec(model_id);

    let context_window = live
        .context_window
        .or_else(|| fallback.map(|s| s.context_window))
        .unwrap_or(DEFAULT_FALLBACK_CONTEXT_WINDOW);

    let max_output_tokens = live
        .max_output_tokens
        .or_else(|| fallback.map(|s| s.max_output_tokens))
        .unwrap_or(DEFAULT_FALLBACK_MAX_OUTPUT_TOKENS);

    let supports_vision = live
        .supports_vision
        .or_else(|| fallback.map(|s| s.supports_vision))
        .unwrap_or(false);

    let supports_video = live
        .supports_video
        .or_else(|| fallback.map(|s| s.supports_video))
        .unwrap_or(false);

    let supports_reasoning = live
        .supports_reasoning
        .unwrap_or_else(|| infer_supports_reasoning(model_id));

    ModelConfig {
        provider,
        model_id: model_id.to_string(),
        context_window,
        max_output_tokens,
        supports_vision,
        supports_video,
        supports_reasoning,
    }
}

fn first_positive_u64(obj: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(v) = obj.get(*key).and_then(Value::as_u64)
            && v > 0
        {
            return Some(v);
        }
    }
    None
}

fn sanitize_error_body(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "upstream returned an empty error response".to_string();
    }
    const MAX_LEN: usize = 300;
    if trimmed.chars().count() > MAX_LEN {
        let prefix: String = trimmed.chars().take(MAX_LEN).collect();
        format!("{prefix}...")
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_metadata_wins_over_models_json_database() {
        // `gpt-4o` exists in `data/models.json` with context_window 128000,
        // but if a provider reports 256000 live, the live provider value must win.
        let live = ProviderModelMetadata {
            label: Some("Custom GPT-4o".into()),
            context_window: Some(256_000),
            max_output_tokens: Some(32_000),
            supports_vision: Some(false),
            supports_video: None,
            supports_reasoning: Some(true),
        };
        let resolved = resolve_model_config(Provider::OpenRouter, "gpt-4o", &live);
        assert_eq!(resolved.context_window, 256_000);
        assert_eq!(resolved.max_output_tokens, 32_000);
        assert!(!resolved.supports_vision);
        assert!(resolved.supports_reasoning);

        // Partial live metadata: provider overrides `context_window`, while missing
        // `supports_vision` falls back to `data/models.json`.
        let partial = ProviderModelMetadata {
            context_window: Some(300_000),
            ..Default::default()
        };
        let merged_partial = resolve_model_config(Provider::OpenAi, "gpt-4o", &partial);
        assert_eq!(merged_partial.context_window, 300_000);
        assert!(merged_partial.supports_vision);
    }

    #[test]
    fn missing_provider_metadata_falls_back_to_models_json() {
        // When the provider sends only the model ID (e.g., standard OpenAI `/v1/models`),
        // missing metadata fields fall back cleanly to `data/models.json`.
        let payload = serde_json::json!({
            "object": "list",
            "data": [
                { "id": "gpt-4o", "object": "model", "owned_by": "openai" }
            ]
        });
        let entries = parse_openai_models_json(Provider::OpenAi, &payload);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "gpt-4o");
        assert!(entries[0].context_window >= 128_000);
        assert!(entries[0].supports_vision);
    }

    #[test]
    fn gemini_parser_prefers_live_token_limits_and_filters_non_generate_models() {
        let payload = serde_json::json!({
            "models": [
                {
                    "name": "models/gemini-2.5-pro",
                    "displayName": "Gemini 2.5 Pro",
                    "inputTokenLimit": 2097152,
                    "outputTokenLimit": 65536,
                    "thinking": true,
                    "supportedGenerationMethods": ["generateContent", "countTokens"]
                },
                {
                    "name": "models/text-embedding-004",
                    "displayName": "Embedding 004",
                    "supportedGenerationMethods": ["embedContent"]
                }
            ]
        });
        let entries = parse_gemini_models_json(Provider::Gemini, &payload);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "gemini-2.5-pro");
        assert_eq!(entries[0].label, "Gemini 2.5 Pro");
        assert_eq!(entries[0].context_window, 2_097_152);
        assert!(entries[0].supports_reasoning);
    }

    #[test]
    fn anthropic_parser_reads_display_name_and_falls_back_for_context() {
        let payload = serde_json::json!({
            "data": [
                {
                    "id": "claude-sonnet-4-5",
                    "display_name": "Claude Sonnet 4.5",
                    "type": "model"
                }
            ]
        });
        let entries = parse_anthropic_models_json(Provider::Anthropic, &payload);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Claude Sonnet 4.5");
        assert!(entries[0].context_window >= 200_000);
        assert!(entries[0].supports_reasoning);
    }

    #[test]
    fn ollama_show_metadata_extracts_architecture_context_length() {
        let show_payload = serde_json::json!({
            "model_info": {
                "general.architecture": "qwen3",
                "qwen3.context_length": 40960
            },
            "capabilities": ["completion", "tools", "thinking"]
        });
        let meta = extract_ollama_show_metadata(&show_payload);
        assert_eq!(meta.context_window, Some(40_960));
        assert_eq!(meta.supports_reasoning, Some(true));
        assert_eq!(meta.supports_vision, Some(false));
    }
}
