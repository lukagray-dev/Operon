//! Live HTTP `/models` discovery for configured BYOK providers (OpenAI, Anthropic, Gemini, etc.).
//!
//! How it connects:
//! - Uses `providers::credentials` and `providers::provider` base URLs; exposed via `operon-bridge`
//!   when the Settings UI refreshes available models.
