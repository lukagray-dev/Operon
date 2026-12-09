# `operon-rs` Core Foundation (`error`, `events`, `providers`, `config`)

This document describes the Phase 1 core foundation implemented in `crates/operon-rs/src/` for error handling, streaming session events, BYOK LLM providers & live model metadata discovery, and `~/.operon/` atomic configuration storage.

---

## 1. Module Overview

```text
crates/operon-rs/src/
├── lib.rs                      # Public engine module tree & `prelude` re-exports
├── error.rs                    # `OperonError`, `Result<T>`, and JSON-RPC code mapping
├── events/
│   ├── mod.rs
│   └── session.rs              # `SessionEvent`, `SessionCommand`, `StorageScope`, `StorageChangedEvent`
├── providers/
│   ├── mod.rs
│   ├── provider.rs             # 13 `Provider` variants, `SUPPORTED_PROVIDERS`, `WireFamily`
│   ├── credentials.rs          # `SecretString`, `AuthStyle`, `ApiCredentials`
│   ├── capabilities.rs         # `ProviderCapabilities` & schema keyword strip rules
│   ├── model.rs                # `ModelSpec`, `ModelCatalogEntry`, `ModelConfig`
│   ├── catalog.rs              # Embedded `data/models.json` (`OnceLock`) fallback lookup
│   └── discovery.rs            # Live `/models` discovery & per-model metadata resolution
└── config/
    ├── mod.rs
    ├── paths.rs                # `OperonPaths`, tilde expansion & foreign-OS path detection
    ├── atomic.rs               # `PathLockRegistry` + `.tmp-<uuid>` -> `sync_all()` -> `rename`
    ├── watcher.rs              # `OperonWatcher` (150ms debounced `notify` watcher)
    ├── schema/                 # Comment-free `version: 1` JSON schemas
    │   ├── mod.rs
    │   ├── index.rs            # `IndexManifest`, `SessionSummary`, `compute_content_hash`
    │   ├── app.rs              # `AppConfig` (UI fonts/themes/orbs, workspace, sync, behavior)
    │   ├── profile.rs          # `ProfileConfig` (Google account, 13 providers, defaults, autofill)
    │   ├── permissions.rs      # `PermissionsConfig` (`tools_enabled`, `allowed_directories`, groups)
    │   ├── mcp.rs              # `McpConfig` (`stdio` / `http` servers & inbound allowlists)
    │   └── cron.rs             # `CronConfig` (scheduled jobs & connector delivery targets)
    └── loader/
        ├── mod.rs
        ├── bootstrap.rs        # Idempotent first-boot creation of `~/.operon/` layout & templates
        └── persistence.rs      # `ConfigStore` & `SettingsBundle` async persistence
```

---

## 2. Unified Error Handling (`error.rs`)

[error.rs](../../crates/operon-rs/src/error.rs) defines `OperonError` (`thiserror::Error`) and `pub type Result<T> = std::result::Result<T, OperonError>;`:

* **Domain Variants:** `Io { path, source }`, `Json { context, source }`, `Validation`, `PathOutsideRoot { path, root }`, `ProtectedFile`, `NotFound`, `AuthRequired`, `PermissionDenied`, `Provider { provider, status, message }`, `Http`, `Tool { tool, message }`, `Session`, and `Watcher`.
* **JSON-RPC 2.0 Mapping (`OperonError::rpc_code`):**
  * `-32602` — `Validation`, `NotFound`
  * `-32001` — `PermissionDenied`, `ProtectedFile`, `PathOutsideRoot`
  * `-32002` — `AuthRequired`
  * `-32003` — `Provider`, `Http`
  * `-32603` — `Io`, `Json`, `Tool`, `Session`, `Watcher`

---

## 3. Bidirectional Events & Commands (`events/session.rs`)

[session.rs](../../crates/operon-rs/src/events/session.rs) defines pure, zero-I/O types matching `apps/ui/src/ts/shared/types.ts` 1:1:

* **`SessionEvent` (`#[serde(tag = "type")]`):** Mirrors `SessionEventPayload` across all 22 variants (`WorkSpanTick`, `ThinkingDelta`, `ToolCallStart`, `ToolCallArgsReady`, `ToolCallProgress`, `ToolCallResult`, `TextDelta`, `WorkSpanClosed`, `AskQuestion`, `ApprovalRequired`, `OutOfBoundsDirPrompt`, `SubagentSpawned`, `SubagentProgress`, `SubagentCompleted`, `SubagentFailed`, `CompactionStarted`, `CompactionOccurred`, `TokenUsageUpdated`, `TurnComplete`, `Done`, `Cancelled`, `Error`). Optional `None` fields are omitted with `#[serde(skip_serializing_if = "Option::is_none")]`.
* **`SessionCommand`:** Inbound control commands delivered to a session turn over `tokio::sync::mpsc` (`Approve`, `Deny`, `AllowDirectoryOnce`, `AllowAndAddDirectory`, `AskResponse`, `Cancel`).
* **`StorageChangedEvent` & `StorageScope`:** Emits `{ paths, scopes }` with lowercase scopes (`index`, `config`, `memory`, `session`).

---

## 4. Providers, Credentials, Catalog & Live Discovery (`providers/`)

### 4.1 Providers & Wire Families ([provider.rs](../../crates/operon-rs/src/providers/provider.rs))

`Provider` models all 13 providers rendered in the Settings UI (`SUPPORTED_PROVIDERS`), grouped into three HTTP/SSE `WireFamily` protocols:
* **`WireFamily::Gemini`:** `gemini` (`https://generativelanguage.googleapis.com`)
* **`WireFamily::Anthropic`:** `anthropic` (`https://api.anthropic.com`)
* **`WireFamily::OpenAiCompatible`:** `openai`, `openrouter`, `groq`, `deepseek`, `mistral`, `moonshot`, `qwen`, `nvidia`, `huggingface`, `ollama` (API key optional), `custom` (API key optional)

### 4.2 Redacted Credentials ([credentials.rs](../../crates/operon-rs/src/providers/credentials.rs))

* `SecretString` serializes transparently to plain JSON in `config/profile.json` (for zero-friction Google Drive `appDataFolder` sync), while `Debug` and `Display` always output `"[REDACTED]"`.
* `SecretString::redact_preview()` formats non-empty keys as deterministic UI masks (e.g., `sk-••••1234`, or `••••••••` for short keys) for `profile_redacted`.
* `SecretString::is_masked_placeholder()` detects untouched masked previews so `ConfigStore::save_profile` and `ConfigStore::resolve_provider_credentials` preserve the real stored key on disk.

### 4.3 Embedded Fallback Catalog ([catalog.rs](../../crates/operon-rs/src/providers/catalog.rs))

* Embeds `crates/operon-rs/src/providers/data/models.json` via `include_str!` and parses it lazily once into a `OnceLock<HashMap<String, ModelSpec>>`.
* `lookup_model_spec(model_id)` normalizes lowercase IDs, strips Google's `models/` prefix, and falls back to vendor-stripped short aliases (`provider/model` $\rightarrow$ `model`).
* Provides `infer_supports_reasoning()` and `default_entries_for_provider()` for offline `provider.list`.

### 4.4 Provider-First Live Discovery & Model Metadata ([discovery.rs](../../crates/operon-rs/src/providers/discovery.rs))

* **`discover_models(client, creds)`:** Queries the provider's live `/models` endpoint (`/v1beta/models` for Gemini, `/v1/models` for Anthropic, `/models` for OpenAI-compatible endpoints) as soon as credentials are supplied.
* **`fetch_model_metadata(client, creds, model_id)`:** Queries the provider's per-model endpoint (`/v1beta/models/{id}`, `/v1/models/{id}`, `/models/{id}`, or Ollama `POST /api/show`) when a user selects a model.
* **Provider-First Resolution (`resolve_model_config` / `merge_with_catalog`):**
  1. Any metadata returned directly by the provider (`context_window`, `max_output_tokens`, `supports_vision`, `supports_video`, `supports_reasoning`, display label) always takes precedence.
  2. `data/models.json` (`catalog::lookup_model_spec`) is used **only** for fields the provider omits (or when the provider does not expose a per-model metadata endpoint), falling back to `DEFAULT_FALLBACK_CONTEXT_WINDOW` (`128_000`) and `DEFAULT_FALLBACK_MAX_OUTPUT_TOKENS` (`8_192`) if neither source specifies a value.
  3. Authentication failures (`HTTP 401` / `403`) propagate as `OperonError::Provider` with sanitized error bodies.

---

## 5. `~/.operon/` Layout, Atomic Persistence & Watcher (`config/`)

### 5.1 Paths & Cross-OS Helpers ([paths.rs](../../crates/operon-rs/src/config/paths.rs))

* `OperonPaths::resolve_default()` checks `OPERON_HOME` first and otherwise resolves `dirs::home_dir().join(".operon")`. `OperonPaths::from_root(path)` supports Tauri Mobile app-private storage and isolated tests.
* `OperonPaths::expand_tilde()` maps `~/.operon/...` onto the resolved root (so `OPERON_HOME` and mobile roots work transparently) and expands `~/` / `~\` against the user home directory.
* `is_foreign_os_path()` detects Windows drive/UNC paths on POSIX and POSIX absolute paths on Windows.

### 5.2 Atomic Writes & Per-Path Locks ([atomic.rs](../../crates/operon-rs/src/config/atomic.rs))

* `PathLockRegistry` maintains per-path `tokio::sync::Mutex<()>` guards keyed by normalized/canonical path inside a short-lived `std::sync::Mutex` map (never held across `.await`).
* `atomic_write_bytes` / `atomic_write_json` create missing parent directories, write to a sibling `.<filename>.tmp-<uuid>` file, flush with `File::sync_all()`, and atomically replace the target via `std::fs::rename` (removing the temp file on failure). Async `*_locked` wrappers offload blocking disk I/O via `tokio::task::spawn_blocking`.

### 5.3 Comment-Free `version: 1` Schemas (`config/schema/`)

All schemas serialize as pretty, comment-free JSON matching `apps/ui/src/ts/shared/types.ts` 1:1:
* **[index.rs](../../crates/operon-rs/src/config/schema/index.rs):** `IndexManifest`, `SessionSummary`, `SessionMode`, `HostKind`, and `compute_content_hash()` (`sha256:<hex>`).
* **[app.rs](../../crates/operon-rs/src/config/schema/app.rs):** `AppConfig` (`ui`, `workspace`, `sync`, `behavior`) including numeric `CloseButtonAction` (`0 | 1`).
* **[profile.rs](../../crates/operon-rs/src/config/schema/profile.rs):** `ProfileConfig` seeding all 13 UI providers (`enabled: false`, empty keys, default base URLs) and empty `defaults` on first boot, plus `redacted()` and `preserve_masked_secrets()`.
* **[permissions.rs](../../crates/operon-rs/src/config/schema/permissions.rs):** `PermissionsConfig` seeding `tools_enabled: true`, `allowed_directories: ["~/.operon/workspace"]`, and conservative `ask_all` presets for `fs_tools`, `global_tools`, and `browser_tools` (`None` on Android/iOS via `#[cfg]`). `ToolGroupPolicy` flattens individual tool decisions alongside `mode` and fails closed to `Deny` for unknown tools in `Custom` mode.
* **[mcp.rs](../../crates/operon-rs/src/config/schema/mcp.rs):** `McpConfig` (`stdio` / `http` transport + optional `McpInboundConfig`).
* **[cron.rs](../../crates/operon-rs/src/config/schema/cron.rs):** `CronConfig`, `CronJobConfig`, and `CronDeliveryConfig`.

### 5.4 First-Boot Bootstrap & `ConfigStore` (`config/loader/`)

* **[bootstrap.rs](../../crates/operon-rs/src/config/loader/bootstrap.rs):** `bootstrap_operon_dir(paths)` idempotently creates the 8 canonical directories (`~/.operon`, `config/`, `memory/`, `workspace/`, `sessions/`, `sessions/research/`, `sessions/work/`, `sessions/connectors/`), writes missing JSON defaults atomically, and seeds starter `memory/SOUL.md` and `memory/MEMORY.md` without overwriting existing files.
* **[persistence.rs](../../crates/operon-rs/src/config/loader/persistence.rs):** `ConfigStore` provides locked async `load_*`, `save_*`, `load_all_settings() -> SettingsBundle`, `add_allowed_directory()`, and `resolve_provider_credentials()`:
  * `save_profile()` preserves existing raw keys whenever incoming entries contain masked placeholders and returns `profile_redacted`.
  * `save_permissions()` deduplicates `allowed_directories` while preserving foreign-OS entries verbatim.
  * `save_mcp()` auto-registers newly added MCP servers into `permissions.mcp_tools.servers` with `ask_all` and prunes removed servers.

### 5.5 Debounced Watcher ([watcher.rs](../../crates/operon-rs/src/config/watcher.rs))

* `OperonWatcher::spawn()` watches `paths.root()` non-recursively (capturing `index.json` while excluding `workspace/**`) and `config/`, `memory/`, and `sessions/` recursively via `notify::RecommendedWatcher`.
* Filters out `.tmp-*` atomic temp files, coalesces bursts over a `150ms` trailing-edge debounce window, and emits deduplicated `StorageChangedEvent` payloads.

---

## 6. Verification

Verified with `cargo test --workspace --all-targets` (`47` tests passing: `38` in `operon-rs`, `2` in `operon-bridge`, `3` in `operon` CLI, `4` in `operon-tauri`) and `cargo clippy --workspace --all-targets -- -D warnings` (`0` warnings, `0` errors).
