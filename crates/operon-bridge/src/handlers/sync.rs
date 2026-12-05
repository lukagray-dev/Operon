//! Google OAuth 2.0 PKCE and Drive `appDataFolder` sync RPC handlers (`auth.*`, `sync.*`).
//!
//! What this file does:
//! - Handles `auth.status`, `auth.signin`, `auth.signout`, and `sync.now`.
//!
//! How it connects:
//! - Delegates PKCE token lifecycle and SHA-256 Drive diffing to `operon_rs::sync`.
