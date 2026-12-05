//! Schema for `~/.operon/config/profile.json` (Google metadata, BYOK keys, model defaults, autofill).
//!
//! How it connects:
//! - Provides API keys/defaults to `providers` & `session::runner`, Google `sub` identity to `sync`,
//!   and `autofill` fields (`full_name`, `email`, `links`, `custom_fields`) to `tools::browser::browser_fill`.
