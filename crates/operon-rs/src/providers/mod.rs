//! LLM provider identity, model catalog, live discovery, and redacted credentials.
//!
//! What this module does:
//! - Serves as the single source of truth for supported providers (all 13 UI providers),
//!   model context limits, vision/video capabilities, and API key handling.
//!
//! How it connects:
//! - Read by `config::schema::profile` (user BYOK keys & defaults), `context::normalize`
//!   (wire format selection), `context::token_tracker` (context window size), and
//!   `tools::fs::view_media` / `tools::browser::browser_snapshot` (vision capability checks).

pub mod capabilities;
pub mod catalog;
pub mod credentials;
pub mod discovery;
pub mod model;
pub mod provider;

pub use capabilities::ProviderCapabilities;
pub use catalog::{default_entries_for_provider, infer_supports_reasoning, lookup_model_spec};
pub use credentials::{ApiCredentials, AuthStyle, SecretString};
pub use discovery::{
    ProviderHttpClient, discover_models, fetch_model_metadata, resolve_model_config,
};
pub use model::{ModelCatalogEntry, ModelConfig, ModelSpec};
pub use provider::{Provider, SUPPORTED_PROVIDERS, WireFamily};
