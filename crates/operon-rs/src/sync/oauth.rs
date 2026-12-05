//! Direct Google OAuth 2.0 (PKCE) with `drive.appdata` scope and OS Keychain / Keystore token storage.
//!
//! What this file does:
//! - Performs local PKCE sign-in, stores refresh tokens securely in OS Keychain / Android Keystore / iOS Keychain,
//!   and refreshes access + ID tokens on demand.
//!
//! How it connects:
//! - Updates `google_account` in `config/profile.json` and supplies tokens to `sync::drive` and `operon-bridge::remote`.
