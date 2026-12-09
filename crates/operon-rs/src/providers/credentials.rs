//! `SecretString` wrapper (redacts API keys in `Debug`/logs) and `ApiCredentials`.
//!
//! What this file does:
//! - Wraps raw BYOK API keys so accidental `{:?}` or `{}` formatting in `tracing` logs
//!   always emits `[REDACTED]`, never the plaintext secret.
//! - Generates deterministic UI preview masks (`sk-••••1234`) for `profile_redacted` and
//!   detects untouched masked placeholders on `settings.save_profile` / `provider.discover`.
//!
//! How it connects:
//! - Used by `config::schema::profile` (plain JSON BYOK storage) and `providers::discovery`
//!   / `session::runner::http` when authenticating provider HTTP requests.

use serde::{Deserialize, Serialize};
use std::fmt;

use super::provider::Provider;

/// Bullet character repeated in redacted API key previews returned to the UI.
const MASK_BULLETS: &str = "••••";

/// Plain-JSON serializable secret string whose `Debug` and `Display` implementations
/// always redact the underlying value.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretString(String);

impl SecretString {
    /// Creates a new `SecretString` wrapping `raw`.
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    /// Returns the raw underlying secret string for HTTP headers or persistence.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Returns `true` if the secret is empty or whitespace-only.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }

    /// Produces a deterministic masked preview for `profile_redacted` (e.g., `sk-••••1234`).
    ///
    /// Empty keys remain `""`. Non-empty keys always yield at least 8 characters when long
    /// enough or `••••••••` when short so the UI's `configured` and auto-discovery checks
    /// continue to recognize an enabled key without exposing the secret.
    #[must_use]
    pub fn redact_preview(&self) -> String {
        let trimmed = self.0.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        let chars: Vec<char> = trimmed.chars().collect();
        if chars.len() <= 8 {
            return "••••••••".to_string();
        }
        let prefix: String = chars.iter().take(3).collect();
        let suffix: String = chars[chars.len() - 4..].iter().collect();
        format!("{prefix}{MASK_BULLETS}{suffix}")
    }

    /// Returns `true` if `candidate` looks like an untouched masked placeholder produced by
    /// [`Self::redact_preview`], or matches this secret's exact redacted preview.
    #[must_use]
    pub fn is_masked_placeholder(candidate: &str, existing: &Self) -> bool {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return false;
        }
        if !existing.is_empty() && trimmed == existing.redact_preview() {
            return true;
        }
        trimmed.contains(MASK_BULLETS)
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("\"[REDACTED]\"")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// HTTP authentication mechanism expected by a provider endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthStyle {
    /// `Authorization: Bearer <api_key>` header (OpenAI-compatible endpoints).
    Bearer,
    /// `x-api-key: <api_key>` + `anthropic-version` header (Anthropic Messages API).
    XApiKey,
    /// `x-goog-api-key: <api_key>` header (Google Gemini REST API).
    GoogleApiKey,
}

/// Resolved provider credentials used for `/models` discovery and inference requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiCredentials {
    /// Target provider enum variant.
    pub provider: Provider,
    /// Redacted-in-logs API key.
    pub api_key: SecretString,
    /// Resolved base URL (falls back to `provider.default_base_url()` when empty).
    pub base_url: String,
}

impl ApiCredentials {
    /// Builds credentials, normalizing empty `base_url` to `provider.default_base_url()`
    /// and stripping trailing slashes for consistent URL joins.
    #[must_use]
    pub fn new(provider: Provider, api_key: SecretString, base_url: impl Into<String>) -> Self {
        let raw_url = base_url.into();
        let trimmed = raw_url.trim();
        let resolved = if trimmed.is_empty() {
            provider.default_base_url().to_string()
        } else {
            trimmed.trim_end_matches('/').to_string()
        };
        Self {
            provider,
            api_key,
            base_url: resolved,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_redacts_in_debug_and_display_but_serializes_json() {
        let secret = SecretString::new("sk-ant-secret-9876543210");
        assert_eq!(format!("{secret}"), "[REDACTED]");
        assert_eq!(format!("{secret:?}"), "\"[REDACTED]\"");
        assert!(!format!("{secret:?}").contains("9876543210"));

        let json = serde_json::to_string(&secret).expect("serialize");
        assert_eq!(json, "\"sk-ant-secret-9876543210\"");
        let parsed: SecretString = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.expose(), "sk-ant-secret-9876543210");
    }

    #[test]
    fn redact_preview_and_placeholder_detection_work_for_long_and_short_keys() {
        let long = SecretString::new("AIzaSy1234567890abcd");
        let preview = long.redact_preview();
        assert_eq!(preview, "AIz••••abcd");
        assert!(preview.chars().count() >= 8);
        assert!(SecretString::is_masked_placeholder(&preview, &long));
        assert!(!SecretString::is_masked_placeholder(
            "AIzaSyNewKey9999",
            &long
        ));

        let short = SecretString::new("short");
        assert_eq!(short.redact_preview(), "••••••••");
        assert!(SecretString::is_masked_placeholder("••••••••", &short));

        let empty = SecretString::new("");
        assert_eq!(empty.redact_preview(), "");
    }

    #[test]
    fn api_credentials_normalizes_base_url() {
        let creds = ApiCredentials::new(
            Provider::OpenAi,
            SecretString::new("sk-test"),
            "https://proxy.example.com/v1///",
        );
        assert_eq!(creds.base_url, "https://proxy.example.com/v1");

        let default_creds = ApiCredentials::new(Provider::Gemini, SecretString::new("AIza123"), "");
        assert_eq!(
            default_creds.base_url,
            "https://generativelanguage.googleapis.com"
        );
    }
}
