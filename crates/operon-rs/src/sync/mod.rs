//! Zero-server Google OAuth 2.0 PKCE authentication and Google Drive `appDataFolder` sync.
//!
//! How it connects:
//! - Uses `config` (`OperonPaths`, `index.json`, `atomic`) and `session::store` metadata.
//! - Provides the Google ID token to `operon-bridge` for remote-control WebSocket relay auth.

pub mod device;
pub mod drive;
pub mod oauth;
