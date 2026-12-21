//! Zero-server Google OAuth 2.0 PKCE authentication and Google Drive `appDataFolder` sync.
//!
//! How it connects:
//! - Uses `config` (`OperonPaths`, `index.json`, `atomic`) and `session::store` metadata.
//! - Supplies Google ID tokens & exchanged Firebase Auth sessions to `operon-bridge::remote`.

pub mod device;
pub mod drive;
pub mod oauth;
