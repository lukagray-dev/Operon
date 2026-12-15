//! Schema for `~/.operon/config/profile.json` (Google metadata, BYOK keys, model defaults, autofill).
//!
//! What this file does:
//! - Models `ProfileConfig` matching `apps/ui/src/ts/shared/types.ts` 1:1.
//! - Pre-seeds all 13 UI providers (`disabled`, empty keys, canonical default base URLs)
//!   with empty `defaults` on first boot.
//! - Provides `redacted()` for `profile_redacted` responses and `preserve_masked_secrets()`
//!   so `settings.save_profile` never overwrites stored raw keys with masked placeholders.
//!
//! How it connects:
//! - Provides API keys/defaults to `providers` & `session::runner`, Google `sub` identity to `sync`,
//!   and `autofill` fields (`full_name`, `email`, `links`, `custom_fields`) to `tools::browser::browser_fill`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::providers::{SUPPORTED_PROVIDERS, SecretString};

/// Current schema version for `config/profile.json`.
pub const PROFILE_SCHEMA_VERSION: u32 = 1;

/// Google account identity cached in `~/.operon/config/profile.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleAccountProfile {
    /// Immutable Google OpenID subject identifier.
    pub sub: String,
    /// User's primary email address.
    pub email: String,
    /// User's display name.
    pub name: String,
    /// Profile avatar URL or data URI.
    pub avatar_url: String,
}

/// Single BYOK LLM provider entry stored in `~/.operon/config/profile.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfigEntry {
    /// BYOK API key (redacted in logs via `SecretString`, plain JSON on disk).
    pub api_key: SecretString,
    /// Provider API base URL.
    pub base_url: String,
    /// Whether the provider is enabled in the prompt model switcher.
    pub enabled: bool,
}

/// Mode-level default provider/model selections stored in `config/profile.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderListDefaults {
    /// Default provider ID for AI Research (`""` until user configures one).
    pub research_provider: String,
    /// Default model ID for AI Research (`""` until user configures one).
    pub research_model: String,
    /// Default provider ID for Operon Work (`""` until user configures one).
    pub work_provider: String,
    /// Default model ID for Operon Work (`""` until user configures one).
    pub work_model: String,
}

/// Profile links stored under `profile.json -> autofill.links`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutofillLinks {
    /// GitHub profile URL.
    pub github: String,
    /// LinkedIn profile URL.
    pub linkedin: String,
    /// Personal portfolio / website URL.
    pub portfolio: String,
}

/// Form autofill data stored in `profile.json -> autofill` for `browser_fill`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutofillProfile {
    /// User's full name.
    pub full_name: String,
    /// Contact email address.
    pub email: String,
    /// Contact phone number.
    pub phone: String,
    /// City / region / country string.
    pub location: String,
    /// Social and portfolio URLs.
    pub links: AutofillLinks,
    /// Arbitrary key-value pairs for custom application form fields.
    pub custom_fields: BTreeMap<String, String>,
}

/// Root `~/.operon/config/profile.json` identity, BYOK keys, defaults & autofill schema.
///
/// Matches `ProfileConfig` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileConfig {
    /// Schema version (`1`).
    pub version: u32,
    /// Cached Google account metadata (`null` when signed out).
    pub google_account: Option<GoogleAccountProfile>,
    /// Per-provider credentials keyed by provider ID (`gemini`, `anthropic`, etc.).
    pub providers: BTreeMap<String, ProviderConfigEntry>,
    /// Mode defaults for Research and Work turns.
    pub defaults: ProviderListDefaults,
    /// Form autofill identity and custom fields.
    pub autofill: AutofillProfile,
}

impl Default for ProfileConfig {
    /// Builds the first-boot `profile.json` seeding all 13 UI providers (disabled, empty keys,
    /// default base URLs) and empty mode `defaults` until the user configures a provider.
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        for &provider in SUPPORTED_PROVIDERS {
            providers.insert(
                provider.id().to_string(),
                ProviderConfigEntry {
                    api_key: SecretString::default(),
                    base_url: provider.default_base_url().to_string(),
                    enabled: false,
                },
            );
        }

        Self {
            version: PROFILE_SCHEMA_VERSION,
            google_account: None,
            providers,
            defaults: ProviderListDefaults::default(),
            autofill: AutofillProfile::default(),
        }
    }
}

impl ProfileConfig {
    /// Returns a cloned copy of `ProfileConfig` whose non-empty `api_key` values are
    /// replaced with deterministic masked previews (e.g. `sk-••••1234`) for `profile_redacted`.
    #[must_use]
    pub fn redacted(&self) -> Self {
        let mut cloned = self.clone();
        for entry in cloned.providers.values_mut() {
            entry.api_key = SecretString::new(entry.api_key.redact_preview());
        }
        cloned
    }

    /// Replaces any masked `api_key` placeholders in `self` with the existing raw keys from
    /// `existing` so partial UI saves (such as editing `autofill` or toggling `enabled`) never
    /// overwrite real BYOK keys on disk.
    pub fn preserve_masked_secrets(&mut self, existing: &Self) {
        for (provider_id, entry) in &mut self.providers {
            if let Some(prev) = existing.providers.get(provider_id)
                && SecretString::is_masked_placeholder(entry.api_key.expose(), &prev.api_key)
            {
                entry.api_key = prev.api_key.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_seeds_all_13_providers_disabled_with_empty_defaults() {
        let profile = ProfileConfig::default();
        assert_eq!(profile.version, 1);
        assert_eq!(profile.providers.len(), 13);
        assert!(
            profile
                .providers
                .values()
                .all(|p| !p.enabled && p.api_key.is_empty())
        );
        assert_eq!(profile.defaults.research_provider, "");
        assert_eq!(profile.defaults.work_model, "");
        assert_eq!(
            profile.providers["gemini"].base_url,
            "https://generativelanguage.googleapis.com"
        );
    }

    #[test]
    fn redacted_masks_keys_and_save_preserves_existing_raw_keys() {
        let mut stored = ProfileConfig::default();
        stored.providers.get_mut("openai").expect("openai").api_key =
            SecretString::new("sk-proj-1234567890abcd");
        stored.providers.get_mut("openai").expect("openai").enabled = true;

        let mut ui_payload = stored.redacted();
        assert_eq!(
            ui_payload.providers["openai"].api_key.expose(),
            "sk-••••abcd"
        );

        // User changes autofill without touching the masked openai key, and enters a new gemini key.
        ui_payload.autofill.full_name = "Alex Mercer".into();
        ui_payload
            .providers
            .get_mut("gemini")
            .expect("gemini")
            .api_key = SecretString::new("AIzaSyBrandNewKey9999");

        ui_payload.preserve_masked_secrets(&stored);
        assert_eq!(
            ui_payload.providers["openai"].api_key.expose(),
            "sk-proj-1234567890abcd"
        );
        assert_eq!(
            ui_payload.providers["gemini"].api_key.expose(),
            "AIzaSyBrandNewKey9999"
        );
    }
}
