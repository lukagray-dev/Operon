//! LLM provider catalog, live discovery, and per-model metadata RPC handlers (`provider.*`).
//!
//! What this file does:
//! - Handles `provider.list` (supported providers, configured status, live-discovered
//!   models for configured providers only — zero dummy/hardcoded models for unconfigured
//!   providers — and Research/Work defaults).
//! - Handles `provider.discover` (fetches live models from the provider's `/models` endpoint
//!   when an API key is supplied or saved, falling back to `data/models.json` only for missing
//!   metadata).
//! - Handles `provider.model_metadata` (fetches live per-model metadata such as `context_window`
//!   when the user selects a model, falling back to `data/models.json` only when omitted).
//!
//! How it connects:
//! - Delegates directly to `operon_rs::providers` & `operon_rs::config::ConfigStore`.

use std::collections::HashMap;

use operon_rs::providers::{ApiCredentials, ModelCatalogEntry, Provider, SUPPORTED_PROVIDERS};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::BridgeState;
use crate::protocol::{ERR_INVALID_PARAMS, RpcError};

#[derive(Debug, Deserialize)]
struct DiscoverParams {
    provider_id: String,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ModelMetadataParams {
    provider_id: String,
    model_id: String,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
}

/// Dispatches `provider.*` JSON-RPC methods against `operon-rs`.
pub async fn handle(state: &BridgeState, method: &str, params: Value) -> Result<Value, RpcError> {
    match method {
        "provider.list" => handle_list(state).await,
        "provider.discover" => handle_discover(state, params).await,
        "provider.model_metadata" => handle_model_metadata(state, params).await,
        _ => Err(RpcError::new(-32601, format!("method not found: {method}"))),
    }
}

async fn handle_list(state: &BridgeState) -> Result<Value, RpcError> {
    let profile = state
        .config
        .load_profile_raw()
        .await
        .map_err(|e| RpcError::from_operon(&e))?;

    // Collect configured providers that do not yet have live-discovered models cached.
    let mut uncached_creds: Vec<(&'static str, ApiCredentials)> = Vec::new();
    {
        let cache = state.discovered_models_cache.read().await;
        for &provider in SUPPORTED_PROVIDERS {
            let id = provider.id();
            let Some(entry) = profile.providers.get(id) else {
                continue;
            };
            let configured =
                entry.enabled && (!provider.requires_api_key() || !entry.api_key.is_empty());
            if configured && !cache.contains_key(id) {
                uncached_creds.push((
                    id,
                    ApiCredentials::new(provider, entry.api_key.clone(), entry.base_url.clone()),
                ));
            }
        }
    }

    // Fetch live models concurrently for any configured providers missing from cache.
    if !uncached_creds.is_empty() {
        let mut join_set = JoinSet::new();
        for (id, creds) in uncached_creds {
            let http = state.provider_http.clone();
            join_set.spawn(async move {
                let res = http.discover_models(&creds).await;
                (id, res)
            });
        }

        let mut fetched_map: HashMap<&'static str, Vec<ModelCatalogEntry>> = HashMap::new();
        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok((id, Ok(models))) => {
                    fetched_map.insert(id, models);
                }
                Ok((id, Err(err))) => {
                    tracing::warn!(
                        provider = id,
                        "cold provider.list live discovery skipped: {err}"
                    );
                }
                Err(err) => {
                    tracing::warn!("provider.list discovery task failed: {err}");
                }
            }
        }

        if !fetched_map.is_empty() {
            let mut cache = state.discovered_models_cache.write().await;
            for (id, models) in fetched_map {
                cache.insert(id.to_string(), models);
            }
        }
    }

    let cache = state.discovered_models_cache.read().await;
    let mut providers_out = Vec::with_capacity(SUPPORTED_PROVIDERS.len());

    for &provider in SUPPORTED_PROVIDERS {
        let id = provider.id();
        let entry = profile.providers.get(id);
        let configured = entry
            .is_some_and(|e| e.enabled && (!provider.requires_api_key() || !e.api_key.is_empty()));

        // Never return dummy hardcoded models for unconfigured providers.
        let mut models: Vec<ModelCatalogEntry> = if configured {
            cache.get(id).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };

        // Ensure any explicitly saved default model for a configured provider remains selectable
        // even if live `/models` discovery was offline or omitted preview IDs.
        if configured {
            for default_model_id in [
                (profile.defaults.research_provider == id)
                    .then_some(profile.defaults.research_model.as_str()),
                (profile.defaults.work_provider == id)
                    .then_some(profile.defaults.work_model.as_str()),
            ]
            .into_iter()
            .flatten()
            {
                let trimmed = default_model_id.trim();
                if !trimmed.is_empty() && !models.iter().any(|m| m.id == trimmed) {
                    let spec = operon_rs::providers::lookup_model_spec(trimmed)
                        .cloned()
                        .unwrap_or_default();
                    models.push(ModelCatalogEntry {
                        id: trimmed.to_string(),
                        label: operon_rs::providers::catalog::format_model_label(trimmed),
                        provider: id.to_string(),
                        context_window: spec.context_window,
                        supports_vision: spec.supports_vision,
                        supports_reasoning: operon_rs::providers::infer_supports_reasoning(trimmed),
                    });
                }
            }
        }

        providers_out.push(json!({
            "id": id,
            "label": provider.label(),
            "configured": configured,
            "models": models,
        }));
    }

    Ok(json!({
        "providers": providers_out,
        "defaults": profile.defaults,
    }))
}

async fn handle_discover(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: DiscoverParams = serde_json::from_value(params).map_err(|e| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("invalid params for provider.discover: {e}"),
        )
    })?;

    let provider_id = req.provider_id.trim();
    let provider = Provider::from_id(provider_id).ok_or_else(|| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("unsupported provider_id: '{provider_id}'"),
        )
    })?;

    let creds = state
        .config
        .resolve_provider_credentials(
            provider.id(),
            req.base_url.as_deref(),
            req.api_key.as_deref(),
        )
        .await
        .map_err(|e| RpcError::from_operon(&e))?;

    if creds.provider.requires_api_key()
        && creds.api_key.is_empty()
        && req.base_url.as_deref().unwrap_or("").trim().is_empty()
    {
        return Ok(json!({
            "provider_id": provider.id(),
            "models": []
        }));
    }

    let models = state
        .provider_http
        .discover_models(&creds)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;

    {
        let mut cache = state.discovered_models_cache.write().await;
        cache.insert(provider.id().to_string(), models.clone());
    }

    Ok(json!({
        "provider_id": provider.id(),
        "models": models,
    }))
}

async fn handle_model_metadata(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: ModelMetadataParams = serde_json::from_value(params).map_err(|e| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("invalid params for provider.model_metadata: {e}"),
        )
    })?;

    let provider_id = req.provider_id.trim();
    let model_id = req.model_id.trim();
    if model_id.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "provider.model_metadata requires a non-empty model_id",
        ));
    }

    let provider = Provider::from_id(provider_id).ok_or_else(|| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("unsupported provider_id: '{provider_id}'"),
        )
    })?;

    let creds = state
        .config
        .resolve_provider_credentials(
            provider.id(),
            req.base_url.as_deref(),
            req.api_key.as_deref(),
        )
        .await
        .map_err(|e| RpcError::from_operon(&e))?;

    let resolved = state
        .provider_http
        .fetch_model_metadata(&creds, model_id)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;

    {
        let mut cache = state.discovered_models_cache.write().await;
        if let Some(entries) = cache.get_mut(provider.id())
            && let Some(existing) = entries.iter_mut().find(|m| m.id == resolved.model_id)
        {
            existing.context_window = resolved.context_window;
            existing.supports_vision = resolved.supports_vision;
            existing.supports_reasoning = resolved.supports_reasoning;
        }
    }

    Ok(json!({
        "provider_id": provider.id(),
        "model_id": resolved.model_id,
        "context_window": resolved.context_window,
        "max_output_tokens": resolved.max_output_tokens,
        "supports_vision": resolved.supports_vision,
        "supports_video": resolved.supports_video,
        "supports_reasoning": resolved.supports_reasoning,
    }))
}
