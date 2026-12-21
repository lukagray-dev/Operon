//! Direct Google OAuth 2.0 (PKCE) with `drive.appdata` scope and secure token storage.
//!
//! What this file does:
//! - Runs local OAuth 2.0 Authorization Code + PKCE (`S256`) using an ephemeral
//!   `http://127.0.0.1:<port>/callback` loopback listener and system browser launch.
//! - Stores the long-lived `refresh_token` in the native OS Keychain on Desktop
//!   (`keyring` crate) or a pluggable `TokenStore` (Android Keystore via JNI on Mobile).
//! - Refreshes `access_token` and `id_token` on demand behind a single-flight mutex so
//!   concurrent Drive sync and Remote Relay calls never race two refresh requests.
//! - Verifies Google ID tokens (`verify_google_id_token`) for `operon-relay`.
//!
//! How it connects:
//! - Updates `google_account` in `config/profile.json` via `ConfigStore`.
//! - Supplies access tokens to `sync::drive` and Firebase Auth sessions to `operon-bridge::remote`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Mutex as AsyncMutex, RwLock};
use url::Url;
use uuid::Uuid;

use crate::config::ConfigStore;
use crate::config::schema::GoogleAccountProfile;
use crate::error::{OperonError, Result};
use crate::providers::ProviderHttpClient;

/// Google OAuth scopes requested during Operon sign-in (`drive.appdata` + OIDC identity).
pub const GOOGLE_OAUTH_SCOPES: &str =
    "openid email profile https://www.googleapis.com/auth/drive.appdata";

/// Environment variable supplying the Google Cloud OAuth 2.0 Client ID.
pub const GOOGLE_CLIENT_ID_ENV: &str = "OPERON_GOOGLE_CLIENT_ID";
/// Optional environment variable supplying a Desktop/Installed OAuth Client Secret.
pub const GOOGLE_CLIENT_SECRET_ENV: &str = "OPERON_GOOGLE_CLIENT_SECRET";
/// Environment variable supplying the Firebase Web API key for `accounts:signInWithIdp`.
pub const FIREBASE_API_KEY_ENV: &str = "OPERON_FIREBASE_API_KEY";
/// Environment variable supplying the Firebase Realtime Database root URL.
pub const FIREBASE_DATABASE_URL_ENV: &str = "OPERON_FIREBASE_DATABASE_URL";

/// Resolved Firebase Auth + Realtime Database configuration for P2P signaling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirebaseConfig {
    /// Firebase Web API key (`OPERON_FIREBASE_API_KEY`).
    pub api_key: String,
    /// Firebase Realtime Database root URL without trailing slash.
    pub database_url: String,
}

/// Active Firebase Auth session obtained by silently exchanging the Google OAuth `id_token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirebaseSession {
    /// Stable per-user Firebase Auth UID (`localId`).
    pub uid: String,
    /// Firebase Auth ID token passed as `?auth=<id_token>` to RTDB REST/SSE requests.
    pub id_token: String,
    /// Firebase Auth refresh token used to mint new Firebase ID tokens silently.
    pub refresh_token: Option<String>,
    /// Expiration epoch seconds.
    pub expires_at_epoch: u64,
}

/// Resolves Firebase Auth & RTDB config (`env` -> `config.sync.firebase_database_url` -> `option_env!`).
#[must_use]
pub fn resolve_firebase_config(
    app_cfg: &crate::config::schema::AppConfig,
) -> Option<FirebaseConfig> {
    let api_key = std::env::var(FIREBASE_API_KEY_ENV)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            option_env!("OPERON_FIREBASE_API_KEY")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })?;

    let raw_db_url = std::env::var(FIREBASE_DATABASE_URL_ENV)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let cfg = app_cfg.sync.firebase_database_url.trim();
            (!cfg.is_empty()).then(|| cfg.to_string())
        })
        .or_else(|| {
            option_env!("OPERON_FIREBASE_DATABASE_URL")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })?;

    let database_url = raw_db_url.trim_end_matches('/').to_string();
    if !(database_url.starts_with("https://") || database_url.starts_with("http://")) {
        return None;
    }

    Some(FirebaseConfig {
        api_key,
        database_url,
    })
}

/// Keyring service identifier shared across Desktop (`operon` daemon & Tauri Desktop).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const KEYRING_SERVICE_NAME: &str = "dev.operon.client";
/// Keyring account entry name holding the Google OAuth refresh token.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const KEYRING_REFRESH_TOKEN_USER: &str = "google_oauth_refresh_token";
/// Refresh access/ID tokens 60 seconds prior to expiration.
const TOKEN_REFRESH_MARGIN_SECS: u64 = 60;
/// Maximum time we wait for the user to finish browser OAuth consent.
const OAUTH_CALLBACK_TIMEOUT: Duration = Duration::from_secs(180);

/// Public Google OAuth status returned by `auth.status`, `auth.signin`, and `auth.signout`.
///
/// Mirrors `AuthStatusResult` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthStatus {
    /// `true` only when both `google_account` metadata AND a local refresh token exist.
    pub signed_in: bool,
    /// Cached Google account identity (`null` when signed out).
    pub account: Option<GoogleAccountProfile>,
}

/// Optional per-call OAuth client overrides passed via `auth.signin` params.
#[derive(Debug, Clone, Default)]
pub struct OAuthClientOverride {
    /// Optional Google OAuth Client ID override.
    pub client_id: Option<String>,
    /// Optional Google OAuth Client Secret override.
    pub client_secret: Option<String>,
}

/// Verified claims extracted from a Google ID token via `tokeninfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedIdTokenClaims {
    /// Immutable Google OpenID subject identifier (`sub`).
    pub sub: String,
    /// Verified email address, if present.
    pub email: Option<String>,
    /// Audience (`aud`) client ID claim, if present.
    pub aud: Option<String>,
    /// Token expiration epoch seconds (`exp`), if present.
    pub exp: Option<u64>,
}

/// Configurable Google OAuth2 / OIDC & Firebase Auth endpoints (overridable in tests).
#[derive(Debug, Clone)]
pub struct GoogleOAuthEndpoints {
    /// Browser authorization consent endpoint.
    pub auth_url: String,
    /// Authorization code & refresh token exchange endpoint.
    pub token_url: String,
    /// OpenID Connect userinfo profile endpoint.
    pub userinfo_url: String,
    /// OAuth2 token revocation endpoint.
    pub revoke_url: String,
    /// Google ID token verification endpoint.
    pub tokeninfo_url: String,
    /// Firebase Auth REST `accounts:signInWithIdp` endpoint.
    pub firebase_signin_url: String,
    /// Firebase Secure Token refresh endpoint.
    pub firebase_token_url: String,
}

impl Default for GoogleOAuthEndpoints {
    fn default() -> Self {
        Self {
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_url: "https://oauth2.googleapis.com/token".to_string(),
            userinfo_url: "https://openidconnect.googleapis.com/v1/userinfo".to_string(),
            revoke_url: "https://oauth2.googleapis.com/revoke".to_string(),
            tokeninfo_url: "https://oauth2.googleapis.com/tokeninfo".to_string(),
            firebase_signin_url: "https://identitytoolkit.googleapis.com/v1/accounts:signInWithIdp"
                .to_string(),
            firebase_token_url: "https://securetoken.googleapis.com/v1/token".to_string(),
        }
    }
}

/// Secure local persistence abstraction for the long-lived Google OAuth refresh token.
pub trait TokenStore: Send + Sync {
    /// Reads the stored refresh token, returning `Ok(None)` if not signed in.
    fn load_refresh_token(&self) -> Result<Option<String>>;
    /// Stores or replaces the refresh token securely.
    fn save_refresh_token(&self, refresh_token: &str) -> Result<()>;
    /// Deletes any stored refresh token.
    fn delete_refresh_token(&self) -> Result<()>;
}

/// Host abstraction for opening the Google OAuth consent URL in the user's browser.
pub trait OAuthBrowserLauncher: Send + Sync {
    /// Launches the system browser (or Android `ACTION_VIEW` intent) at `url`.
    fn open_url(&self, url: &str) -> Result<()>;
}

/// Desktop OS Keychain implementation backed by the `keyring` crate.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Default)]
pub struct KeyringTokenStore;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl KeyringTokenStore {
    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE_NAME, KEYRING_REFRESH_TOKEN_USER)
            .map_err(|e| OperonError::AuthRequired(format!("OS keychain unavailable: {e}")))
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl TokenStore for KeyringTokenStore {
    fn load_refresh_token(&self) -> Result<Option<String>> {
        let entry = self.entry()?;
        match entry.get_password() {
            Ok(secret) if !secret.trim().is_empty() => Ok(Some(secret)),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(OperonError::AuthRequired(format!(
                "failed to read refresh token from OS keychain: {err}"
            ))),
        }
    }

    fn save_refresh_token(&self, refresh_token: &str) -> Result<()> {
        let entry = self.entry()?;
        entry.set_password(refresh_token).map_err(|err| {
            OperonError::AuthRequired(format!(
                "failed to save refresh token in OS keychain: {err}"
            ))
        })
    }

    fn delete_refresh_token(&self) -> Result<()> {
        let entry = self.entry()?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(OperonError::AuthRequired(format!(
                "failed to delete refresh token from OS keychain: {err}"
            ))),
        }
    }
}

/// Desktop system-browser launcher used by `operon` daemon on Windows, macOS, and Linux.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Default)]
pub struct DesktopBrowserLauncher;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl OAuthBrowserLauncher for DesktopBrowserLauncher {
    fn open_url(&self, raw_url: &str) -> Result<()> {
        let parsed = Url::parse(raw_url.trim())
            .map_err(|e| OperonError::Validation(format!("invalid OAuth URL: {e}")))?;
        if parsed.scheme() != "https" {
            return Err(OperonError::Validation(
                "OAuth consent URL must use https://".to_string(),
            ));
        }
        let clean = parsed.to_string();

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // Pass URL via environment variable so `&` and `%` query tokens are never parsed by `cmd.exe`.
            std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "Start-Process -FilePath $env:OPERON_AUTH_URL",
                ])
                .env("OPERON_AUTH_URL", &clean)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| {
                    OperonError::Session(format!("failed to launch system browser: {e}"))
                })?;
        }

        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open")
                .arg(&clean)
                .spawn()
                .map_err(|e| {
                    OperonError::Session(format!("failed to launch system browser: {e}"))
                })?;
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            std::process::Command::new("xdg-open")
                .arg(&clean)
                .spawn()
                .map_err(|e| {
                    OperonError::Session(format!("failed to launch system browser: {e}"))
                })?;
        }

        Ok(())
    }
}

/// In-memory `TokenStore` for automated tests and isolated sandboxes.
#[derive(Debug, Default)]
pub struct MemoryTokenStore {
    token: StdMutex<Option<String>>,
}

impl MemoryTokenStore {
    /// Creates an empty in-memory token store (or pre-seeded when `initial` is `Some`).
    #[must_use]
    pub fn new(initial: Option<String>) -> Self {
        Self {
            token: StdMutex::new(initial),
        }
    }
}

impl TokenStore for MemoryTokenStore {
    fn load_refresh_token(&self) -> Result<Option<String>> {
        let guard = self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Ok(guard.clone())
    }

    fn save_refresh_token(&self, refresh_token: &str) -> Result<()> {
        let mut guard = self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(refresh_token.to_string());
        Ok(())
    }

    fn delete_refresh_token(&self) -> Result<()> {
        let mut guard = self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = None;
        Ok(())
    }
}

/// Mobile fallback token store warning until Android/iOS Keystore bridge is attached.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Debug, Default)]
pub struct FallbackMobileTokenStore {
    inner: MemoryTokenStore,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl TokenStore for FallbackMobileTokenStore {
    fn load_refresh_token(&self) -> Result<Option<String>> {
        self.inner.load_refresh_token()
    }

    fn save_refresh_token(&self, refresh_token: &str) -> Result<()> {
        self.inner.save_refresh_token(refresh_token)
    }

    fn delete_refresh_token(&self) -> Result<()> {
        self.inner.delete_refresh_token()
    }
}

/// Mobile fallback browser launcher returning an explicit error if host JNI hook is absent.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Debug, Default)]
pub struct UnwiredMobileBrowserLauncher;

#[cfg(any(target_os = "android", target_os = "ios"))]
impl OAuthBrowserLauncher for UnwiredMobileBrowserLauncher {
    fn open_url(&self, _url: &str) -> Result<()> {
        Err(OperonError::Session(
            "mobile browser launcher is not attached to this runtime".to_string(),
        ))
    }
}

#[derive(Debug, Clone)]
struct CachedTokenSet {
    access_token: String,
    id_token: Option<String>,
    expires_at_epoch: u64,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GoogleOAuthErrorResponse {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleUserInfoResponse {
    sub: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    picture: String,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenInfoRaw {
    sub: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    aud: Option<String>,
    #[serde(default)]
    exp: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FirebaseSignInResponse {
    #[serde(rename = "localId")]
    local_id: String,
    #[serde(rename = "idToken")]
    id_token: String,
    #[serde(default, rename = "refreshToken")]
    refresh_token: Option<String>,
    #[serde(default, rename = "expiresIn")]
    expires_in: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FirebaseRefreshResponse {
    user_id: String,
    id_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<String>,
}

/// Stateful Google OAuth 2.0 PKCE coordinator shared across `sync::drive` and `remote`.
pub struct GoogleAuthManager {
    config: ConfigStore,
    http: ProviderHttpClient,
    token_store: Arc<dyn TokenStore>,
    browser: Arc<dyn OAuthBrowserLauncher>,
    endpoints: GoogleOAuthEndpoints,
    cache: Arc<RwLock<Option<CachedTokenSet>>>,
    refresh_lock: Arc<AsyncMutex<()>>,
    firebase_cache: Arc<RwLock<Option<FirebaseSession>>>,
    firebase_refresh_lock: Arc<AsyncMutex<()>>,
}

impl std::fmt::Debug for GoogleAuthManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleAuthManager")
            .field("config", &self.config)
            .field("endpoints", &self.endpoints)
            .finish_non_exhaustive()
    }
}

impl GoogleAuthManager {
    /// Constructs a [`GoogleAuthManager`] using platform defaults (OS Keyring on Desktop).
    #[must_use]
    pub fn with_defaults(config: ConfigStore, http: ProviderHttpClient) -> Self {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let token_store: Arc<dyn TokenStore> = Arc::new(KeyringTokenStore);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let token_store: Arc<dyn TokenStore> = Arc::new(FallbackMobileTokenStore::default());

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let browser: Arc<dyn OAuthBrowserLauncher> = Arc::new(DesktopBrowserLauncher);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let browser: Arc<dyn OAuthBrowserLauncher> = Arc::new(UnwiredMobileBrowserLauncher);

        Self::new(
            config,
            http,
            token_store,
            browser,
            GoogleOAuthEndpoints::default(),
        )
    }

    /// Constructs a [`GoogleAuthManager`] with explicit platform/test adapters.
    #[must_use]
    pub fn new(
        config: ConfigStore,
        http: ProviderHttpClient,
        token_store: Arc<dyn TokenStore>,
        browser: Arc<dyn OAuthBrowserLauncher>,
        endpoints: GoogleOAuthEndpoints,
    ) -> Self {
        Self {
            config,
            http,
            token_store,
            browser,
            endpoints,
            cache: Arc::new(RwLock::new(None)),
            refresh_lock: Arc::new(AsyncMutex::new(())),
            firebase_cache: Arc::new(RwLock::new(None)),
            firebase_refresh_lock: Arc::new(AsyncMutex::new(())),
        }
    }

    /// Returns the active sign-in status, verifying both `profile.json` and local token presence.
    pub async fn status(&self) -> Result<AuthStatus> {
        let profile = self.config.load_profile_raw().await?;
        let has_refresh_token = self.token_store.load_refresh_token()?.is_some();

        match (profile.google_account, has_refresh_token) {
            (Some(account), true) => Ok(AuthStatus {
                signed_in: true,
                account: Some(account),
            }),
            _ => Ok(AuthStatus {
                signed_in: false,
                account: None,
            }),
        }
    }

    /// Runs the full browser OAuth 2.0 PKCE sign-in flow and saves tokens + profile metadata.
    pub async fn sign_in(&self, override_cfg: Option<OAuthClientOverride>) -> Result<AuthStatus> {
        let (client_id, client_secret) = self.resolve_client_credentials(override_cfg).await?;

        let (code_verifier, code_challenge) = generate_pkce_pair();
        let expected_state = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());

        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| {
            OperonError::Session(format!("failed to bind OAuth callback port: {e}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| OperonError::Session(format!("failed to inspect callback port: {e}")))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");

        let consent_url = build_consent_url(
            &self.endpoints.auth_url,
            &client_id,
            &redirect_uri,
            &code_challenge,
            &expected_state,
        )?;

        self.browser.open_url(&consent_url)?;

        let code = await_oauth_callback(&listener, &expected_state, OAUTH_CALLBACK_TIMEOUT).await?;
        let token_resp = self
            .exchange_authorization_code(
                &client_id,
                client_secret.as_deref(),
                &code,
                &code_verifier,
                &redirect_uri,
            )
            .await?;

        let refresh_token = token_resp.refresh_token.ok_or_else(|| {
            OperonError::AuthRequired(
                "Google OAuth response omitted refresh_token; ensure prompt=consent is allowed"
                    .to_string(),
            )
        })?;

        let account = self
            .fetch_user_account(&token_resp.access_token, token_resp.id_token.as_deref())
            .await?;

        self.token_store.save_refresh_token(&refresh_token)?;

        let expires_at = now_epoch_secs() + token_resp.expires_in.unwrap_or(3600);
        *self.cache.write().await = Some(CachedTokenSet {
            access_token: token_resp.access_token,
            id_token: token_resp.id_token,
            expires_at_epoch: expires_at,
        });

        let mut profile = self.config.load_profile_raw().await?;
        profile.google_account = Some(account.clone());
        let _ = self.config.save_profile(profile).await?;

        Ok(AuthStatus {
            signed_in: true,
            account: Some(account),
        })
    }

    /// Revokes local Google OAuth tokens (best-effort remote revoke) and clears `profile.json`.
    pub async fn sign_out(&self) -> Result<AuthStatus> {
        let token_to_revoke = {
            let cached = self
                .cache
                .read()
                .await
                .as_ref()
                .map(|c| c.access_token.clone());
            cached.or_else(|| self.token_store.load_refresh_token().ok().flatten())
        };

        if let Some(tok) = token_to_revoke {
            let body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("token", tok.as_str())
                .finish();
            let _ = self
                .http
                .client()
                .post(&self.endpoints.revoke_url)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(body)
                .send()
                .await;
        }

        self.token_store.delete_refresh_token()?;
        *self.cache.write().await = None;
        *self.firebase_cache.write().await = None;

        let mut profile = self.config.load_profile_raw().await?;
        if profile.google_account.is_some() {
            profile.google_account = None;
            let _ = self.config.save_profile(profile).await?;
        }

        Ok(AuthStatus {
            signed_in: false,
            account: None,
        })
    }

    /// Returns a fresh, non-expired Google OAuth2 `access_token` for Drive `appDataFolder` calls.
    pub async fn get_valid_access_token(&self) -> Result<String> {
        Ok(self.get_or_refresh_tokens(false).await?.access_token)
    }

    /// Returns a fresh, non-expired Google OpenID `id_token` for Firebase Auth exchange.
    pub async fn get_valid_id_token(&self) -> Result<String> {
        let tokens = self.get_or_refresh_tokens(true).await?;
        tokens.id_token.ok_or_else(|| {
            OperonError::AuthRequired(
                "Google OAuth token response did not include an id_token; please sign in again"
                    .to_string(),
            )
        })
    }

    /// Silently exchanges the user's Google `id_token` for a scoped Firebase Auth session
    /// (`accounts:signInWithIdp`) so every device sharing the Google account shares one
    /// private RTDB `/users/{uid}` namespace with zero second login UI.
    pub async fn get_valid_firebase_session(&self) -> Result<FirebaseSession> {
        {
            let guard = self.firebase_cache.read().await;
            if let Some(session) = guard.as_ref()
                && session.expires_at_epoch > now_epoch_secs() + TOKEN_REFRESH_MARGIN_SECS
            {
                return Ok(session.clone());
            }
        }

        let _lock = self.firebase_refresh_lock.lock().await;
        {
            let guard = self.firebase_cache.read().await;
            if let Some(session) = guard.as_ref()
                && session.expires_at_epoch > now_epoch_secs() + TOKEN_REFRESH_MARGIN_SECS
            {
                return Ok(session.clone());
            }
        }

        let app_cfg = self.config.load_app().await.unwrap_or_default();
        let fb_cfg = resolve_firebase_config(&app_cfg).ok_or_else(|| {
            OperonError::Validation(
                "Firebase signaling is not configured (OPERON_FIREBASE_API_KEY / OPERON_FIREBASE_DATABASE_URL unset)."
                    .to_string(),
            )
        })?;

        // Fast path: refresh cached Firebase session using its refresh_token.
        let prev_refresh = self
            .firebase_cache
            .read()
            .await
            .as_ref()
            .and_then(|s| s.refresh_token.clone());
        if let Some(rt) = prev_refresh
            && let Ok(refreshed) = self.refresh_firebase_session(&fb_cfg.api_key, &rt).await
        {
            *self.firebase_cache.write().await = Some(refreshed.clone());
            return Ok(refreshed);
        }

        let google_id_token = self.get_valid_id_token().await?;
        let session = self
            .exchange_google_id_token_for_firebase(&fb_cfg.api_key, &google_id_token)
            .await?;
        *self.firebase_cache.write().await = Some(session.clone());
        Ok(session)
    }

    async fn exchange_google_id_token_for_firebase(
        &self,
        api_key: &str,
        google_id_token: &str,
    ) -> Result<FirebaseSession> {
        let mut url = Url::parse(&self.endpoints.firebase_signin_url)
            .map_err(|e| OperonError::Validation(format!("invalid firebase_signin_url: {e}")))?;
        url.query_pairs_mut().append_pair("key", api_key);

        let post_body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("id_token", google_id_token)
            .append_pair("providerId", "google.com")
            .finish();

        let payload = serde_json::json!({
            "postBody": post_body,
            "requestUri": "http://localhost",
            "returnIdpCredential": false,
            "returnSecureToken": true,
        });

        let resp = self.http.client().post(url).json(&payload).send().await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(OperonError::AuthRequired(format!(
                "Firebase signInWithIdp failed (HTTP {status}): {}",
                truncate_diagnostic(&body)
            )));
        }

        let parsed: FirebaseSignInResponse = serde_json::from_str(&body)
            .map_err(|e| OperonError::json("Firebase signInWithIdp response", e))?;
        if parsed.local_id.trim().is_empty() || parsed.id_token.trim().is_empty() {
            return Err(OperonError::AuthRequired(
                "Firebase signInWithIdp response omitted localId or idToken".to_string(),
            ));
        }

        let expires_in = parsed
            .expires_in
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(3600);
        Ok(FirebaseSession {
            uid: parsed.local_id,
            id_token: parsed.id_token,
            refresh_token: parsed.refresh_token.filter(|s| !s.trim().is_empty()),
            expires_at_epoch: now_epoch_secs() + expires_in,
        })
    }

    async fn refresh_firebase_session(
        &self,
        api_key: &str,
        refresh_token: &str,
    ) -> Result<FirebaseSession> {
        let mut url = Url::parse(&self.endpoints.firebase_token_url)
            .map_err(|e| OperonError::Validation(format!("invalid firebase_token_url: {e}")))?;
        url.query_pairs_mut().append_pair("key", api_key);

        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "refresh_token")
            .append_pair("refresh_token", refresh_token)
            .finish();

        let resp = self
            .http
            .client()
            .post(url)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form)
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(OperonError::AuthRequired(format!(
                "Firebase token refresh failed (HTTP {status}): {}",
                truncate_diagnostic(&body)
            )));
        }

        let parsed: FirebaseRefreshResponse = serde_json::from_str(&body)
            .map_err(|e| OperonError::json("Firebase refresh token response", e))?;
        let expires_in = parsed
            .expires_in
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(3600);
        Ok(FirebaseSession {
            uid: parsed.user_id,
            id_token: parsed.id_token,
            refresh_token: parsed
                .refresh_token
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some(refresh_token.to_string())),
            expires_at_epoch: now_epoch_secs() + expires_in,
        })
    }

    /// Verifies an incoming Google `id_token` using Google's `tokeninfo` endpoint.
    ///
    /// Returns [`VerifiedIdTokenClaims`] containing the verified `sub` when valid.
    pub async fn verify_id_token(&self, id_token: &str) -> Result<VerifiedIdTokenClaims> {
        verify_google_id_token(self.http.client(), &self.endpoints.tokeninfo_url, id_token).await
    }

    async fn get_or_refresh_tokens(&self, require_id_token: bool) -> Result<CachedTokenSet> {
        {
            let guard = self.cache.read().await;
            if let Some(cached) = guard.as_ref()
                && cached.expires_at_epoch > now_epoch_secs() + TOKEN_REFRESH_MARGIN_SECS
                && (!require_id_token || cached.id_token.is_some())
            {
                return Ok(cached.clone());
            }
        }

        let _refresh_guard = self.refresh_lock.lock().await;
        // Double-check after acquiring single-flight lock in case another task just refreshed.
        {
            let guard = self.cache.read().await;
            if let Some(cached) = guard.as_ref()
                && cached.expires_at_epoch > now_epoch_secs() + TOKEN_REFRESH_MARGIN_SECS
                && (!require_id_token || cached.id_token.is_some())
            {
                return Ok(cached.clone());
            }
        }

        let refresh_token = self.token_store.load_refresh_token()?.ok_or_else(|| {
            OperonError::AuthRequired("not signed into Google; sign in first".to_string())
        })?;

        let (client_id, client_secret) = self.resolve_client_credentials(None).await?;

        let mut form: Vec<(&str, &str)> = vec![
            ("grant_type", "refresh_token"),
            ("client_id", client_id.as_str()),
            ("refresh_token", refresh_token.as_str()),
        ];
        if let Some(secret) = client_secret.as_deref() {
            form.push(("client_secret", secret));
        }

        let encoded_form = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        let resp = self
            .http
            .client()
            .post(&self.endpoints.token_url)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(encoded_form)
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();

        if !status.is_success() {
            if let Ok(err_json) = serde_json::from_str::<GoogleOAuthErrorResponse>(&body)
                && err_json.error == "invalid_grant"
            {
                let _ = self.token_store.delete_refresh_token();
                *self.cache.write().await = None;
                let detail = err_json
                    .error_description
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| format!(" ({s})"))
                    .unwrap_or_default();
                return Err(OperonError::AuthRequired(format!(
                    "Google session expired or was revoked{detail}; please sign in again"
                )));
            }
            return Err(OperonError::AuthRequired(format!(
                "Google token refresh failed (HTTP {status}): {}",
                truncate_diagnostic(&body)
            )));
        }

        let parsed: GoogleTokenResponse = serde_json::from_str(&body)
            .map_err(|e| OperonError::json("Google refresh token response", e))?;

        if let Some(rotated) = parsed.refresh_token.as_deref()
            && !rotated.trim().is_empty()
        {
            let _ = self.token_store.save_refresh_token(rotated);
        }

        let next = CachedTokenSet {
            access_token: parsed.access_token,
            id_token: parsed.id_token,
            expires_at_epoch: now_epoch_secs() + parsed.expires_in.unwrap_or(3600),
        };
        *self.cache.write().await = Some(next.clone());
        Ok(next)
    }

    async fn resolve_client_credentials(
        &self,
        override_cfg: Option<OAuthClientOverride>,
    ) -> Result<(String, Option<String>)> {
        let app_cfg = self.config.load_app().await.unwrap_or_default();

        let client_id = override_cfg
            .as_ref()
            .and_then(|o| o.client_id.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                std::env::var(GOOGLE_CLIENT_ID_ENV)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                let cfg_id = app_cfg.sync.google_client_id.trim();
                (!cfg_id.is_empty()).then(|| cfg_id.to_string())
            })
            .or_else(|| {
                option_env!("OPERON_GOOGLE_CLIENT_ID")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .ok_or_else(|| {
                OperonError::Validation(
                    "Google Sign-In is not configured in this build (OPERON_GOOGLE_CLIENT_ID is unset)."
                        .to_string(),
                )
            })?;

        let client_secret = override_cfg
            .as_ref()
            .and_then(|o| o.client_secret.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                std::env::var(GOOGLE_CLIENT_SECRET_ENV)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                let cfg_sec = app_cfg.sync.google_client_secret.trim();
                (!cfg_sec.is_empty()).then(|| cfg_sec.to_string())
            })
            .or_else(|| {
                option_env!("OPERON_GOOGLE_CLIENT_SECRET")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            });

        Ok((client_id, client_secret))
    }

    async fn exchange_authorization_code(
        &self,
        client_id: &str,
        client_secret: Option<&str>,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> Result<GoogleTokenResponse> {
        let mut form: Vec<(&str, &str)> = vec![
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", code_verifier),
            ("redirect_uri", redirect_uri),
        ];
        if let Some(secret) = client_secret {
            form.push(("client_secret", secret));
        }

        let encoded_form = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        let resp = self
            .http
            .client()
            .post(&self.endpoints.token_url)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(encoded_form)
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(OperonError::AuthRequired(format!(
                "Google authorization code exchange failed (HTTP {status}): {}",
                truncate_diagnostic(&body)
            )));
        }
        serde_json::from_str(&body)
            .map_err(|e| OperonError::json("Google token exchange response", e))
    }

    async fn fetch_user_account(
        &self,
        access_token: &str,
        id_token: Option<&str>,
    ) -> Result<GoogleAccountProfile> {
        let resp = self
            .http
            .client()
            .get(&self.endpoints.userinfo_url)
            .bearer_auth(access_token)
            .send()
            .await?;
        if resp.status().is_success() {
            let body = resp.text().await?;
            let info: GoogleUserInfoResponse = serde_json::from_str(&body)
                .map_err(|e| OperonError::json("Google userinfo response", e))?;
            if !info.sub.trim().is_empty() {
                let display_name = if info.name.trim().is_empty() {
                    info.email.clone()
                } else {
                    info.name
                };
                return Ok(GoogleAccountProfile {
                    sub: info.sub,
                    email: info.email,
                    name: display_name,
                    avatar_url: info.picture,
                });
            }
        }

        if let Some(jwt) = id_token
            && let Some(claims) = decode_jwt_unverified_payload(jwt)
            && let Some(sub) = claims.get("sub").and_then(|v| v.as_str())
        {
            let email = claims
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let name = claims
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(&email)
                .to_string();
            let avatar_url = claims
                .get("picture")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            return Ok(GoogleAccountProfile {
                sub: sub.to_string(),
                email,
                name,
                avatar_url,
            });
        }

        Err(OperonError::AuthRequired(
            "failed to resolve Google account profile from OAuth response".to_string(),
        ))
    }
}

/// Verifies a Google OpenID `id_token` using [`ProviderHttpClient`] (used by `operon-relay`).
pub async fn verify_id_token_with_client(
    http: &ProviderHttpClient,
    tokeninfo_url: &str,
    id_token: &str,
) -> Result<VerifiedIdTokenClaims> {
    verify_google_id_token(http.client(), tokeninfo_url, id_token).await
}

/// Verifies a Google OpenID `id_token` against Google's `tokeninfo` endpoint.
pub async fn verify_google_id_token(
    client: &reqwest::Client,
    tokeninfo_url: &str,
    id_token: &str,
) -> Result<VerifiedIdTokenClaims> {
    let trimmed = id_token.trim();
    if trimmed.is_empty() {
        return Err(OperonError::AuthRequired(
            "empty Google id_token".to_string(),
        ));
    }

    let mut url = Url::parse(tokeninfo_url)
        .map_err(|e| OperonError::Validation(format!("invalid tokeninfo_url: {e}")))?;
    url.query_pairs_mut().append_pair("id_token", trimmed);

    let resp = client.get(url).send().await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(OperonError::AuthRequired(format!(
            "Google id_token verification rejected (HTTP {status}): {}",
            truncate_diagnostic(&body)
        )));
    }

    let body = resp.text().await?;
    let raw: GoogleTokenInfoRaw = serde_json::from_str(&body)
        .map_err(|e| OperonError::json("Google tokeninfo response", e))?;
    if raw.sub.trim().is_empty() {
        return Err(OperonError::AuthRequired(
            "Google tokeninfo response missing sub claim".to_string(),
        ));
    }

    let exp = raw.exp.as_deref().and_then(|s| s.parse::<u64>().ok());
    if let Some(exp_secs) = exp
        && exp_secs <= now_epoch_secs()
    {
        return Err(OperonError::AuthRequired(
            "Google id_token has expired".to_string(),
        ));
    }

    Ok(VerifiedIdTokenClaims {
        sub: raw.sub,
        email: raw.email,
        aud: raw.aud,
        exp,
    })
}

/// Generates a 64-character URL-safe PKCE `(code_verifier, S256 code_challenge)` pair.
#[must_use]
pub fn generate_pkce_pair() -> (String, String) {
    let mut raw_bytes = Vec::with_capacity(48);
    for _ in 0..3 {
        raw_bytes.extend_from_slice(Uuid::new_v4().as_bytes());
    }
    let verifier = URL_SAFE_NO_PAD.encode(raw_bytes);
    let challenge_digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(challenge_digest);
    (verifier, challenge)
}

fn build_consent_url(
    base_auth_url: &str,
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> Result<String> {
    let mut url = Url::parse(base_auth_url)
        .map_err(|e| OperonError::Validation(format!("invalid Google auth URL: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", GOOGLE_OAUTH_SCOPES)
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    Ok(url.to_string())
}

async fn await_oauth_callback(
    listener: &TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String> {
    let deadline = tokio::time::Instant::now() + timeout;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(OperonError::AuthRequired(
                "Google sign-in timed out waiting for browser callback".to_string(),
            ));
        }

        let accept_res = tokio::time::timeout(remaining, listener.accept()).await;
        let (mut socket, _) = match accept_res {
            Ok(Ok(conn)) => conn,
            Ok(Err(e)) => {
                return Err(OperonError::Session(format!(
                    "OAuth callback listener failed: {e}"
                )));
            }
            Err(_) => {
                return Err(OperonError::AuthRequired(
                    "Google sign-in timed out waiting for browser callback".to_string(),
                ));
            }
        };

        let mut buf = vec![0_u8; 8192];
        let n = socket.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            continue;
        }
        let req_text = String::from_utf8_lossy(&buf[..n]);
        let first_line = req_text.lines().next().unwrap_or("");
        let target_path = first_line.split_whitespace().nth(1).unwrap_or("/");

        if target_path.starts_with("/favicon.ico") {
            let _ = socket
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await;
            continue;
        }

        let parsed = Url::parse(&format!("http://127.0.0.1{target_path}")).map_err(|e| {
            OperonError::AuthRequired(format!("invalid OAuth callback request: {e}"))
        })?;
        let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

        if let Some(oauth_err) = params.get("error") {
            let html = callback_html_page(
                "Sign-in Cancelled",
                "Google sign-in was cancelled or denied. You can close this window.",
            );
            let _ = write_http_html(&mut socket, "400 Bad Request", &html).await;
            return Err(OperonError::AuthRequired(format!(
                "Google OAuth returned error: {oauth_err}"
            )));
        }

        let state_ok = params
            .get("state")
            .is_some_and(|s| s.as_str() == expected_state);
        if !state_ok {
            let html = callback_html_page(
                "Invalid Sign-In State",
                "Security state mismatch on OAuth callback. Please try again from Operon.",
            );
            let _ = write_http_html(&mut socket, "400 Bad Request", &html).await;
            return Err(OperonError::AuthRequired(
                "OAuth callback CSRF state mismatch".to_string(),
            ));
        }

        let Some(code) = params
            .get("code")
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
        else {
            let html = callback_html_page(
                "Missing Authorization Code",
                "Google did not return an authorization code. Please retry sign-in.",
            );
            let _ = write_http_html(&mut socket, "400 Bad Request", &html).await;
            return Err(OperonError::AuthRequired(
                "OAuth callback omitted authorization code".to_string(),
            ));
        };

        let html = callback_html_page(
            "Signed in to Operon",
            "Authentication succeeded. You can close this browser tab and return to Operon.",
        );
        let _ = write_http_html(&mut socket, "200 OK", &html).await;
        return Ok(code.to_string());
    }
}

async fn write_http_html(
    socket: &mut tokio::net::TcpStream,
    status_line: &str,
    html: &str,
) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    socket.write_all(response.as_bytes()).await?;
    socket.flush().await
}

fn callback_html_page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"/><title>{title}</title>\
         <style>body{{margin:0;background:#000;color:#fff;font-family:system-ui,sans-serif;\
         display:flex;align-items:center;justify-content:center;min-height:100vh;}}\
         .card{{max-width:420px;padding:28px 32px;border:1px solid rgba(255,255,255,.16);\
         border-radius:16px;background:rgba(255,255,255,.04);}}\
         h1{{margin:0 0 10px;font-size:20px;font-weight:600;}}\
         p{{margin:0;color:#a0a0a0;font-size:14px;line-height:1.5;}}</style></head>\
         <body><div class=\"card\"><h1>{title}</h1><p>{body}</p></div></body></html>"
    )
}

fn decode_jwt_unverified_payload(jwt: &str) -> Option<serde_json::Value> {
    let payload_part = jwt.split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD.decode(payload_part).ok()?;
    serde_json::from_slice(&decoded).ok()
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn truncate_diagnostic(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= 240 {
        trimmed.to_string()
    } else {
        let prefix: String = trimmed.chars().take(240).collect();
        format!("{prefix}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{OperonPaths, bootstrap_operon_dir};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempEnv {
        dir: PathBuf,
        config: ConfigStore,
    }
    impl TempEnv {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-oauth-{label}-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&dir);
            bootstrap_operon_dir(&paths).expect("bootstrap");
            Self {
                dir,
                config: ConfigStore::new(paths),
            }
        }
    }
    impl Drop for TempEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    struct MockBrowser {
        http: reqwest::Client,
        recorded_verifier_challenge: Arc<StdMutex<Option<String>>>,
    }

    impl OAuthBrowserLauncher for MockBrowser {
        fn open_url(&self, raw_url: &str) -> Result<()> {
            let parsed = Url::parse(raw_url).expect("valid consent url");
            let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
            let redirect_uri = params.get("redirect_uri").expect("redirect_uri").clone();
            let state = params.get("state").expect("state").clone();
            let challenge = params.get("code_challenge").expect("challenge").clone();
            *self.recorded_verifier_challenge.lock().unwrap() = Some(challenge);

            let client = self.http.clone();
            tokio::spawn(async move {
                let mut cb = Url::parse(&redirect_uri).expect("parse redirect_uri");
                cb.query_pairs_mut()
                    .append_pair("code", "mock_auth_code_123")
                    .append_pair("state", &state);
                let _ = client.get(cb).send().await;
            });
            Ok(())
        }
    }

    #[test]
    fn pkce_pair_generates_valid_s256_challenge() {
        let (verifier, challenge) = generate_pkce_pair();
        assert_eq!(verifier.len(), 64);
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge, expected);
    }

    #[tokio::test]
    async fn full_pkce_signin_refresh_single_flight_and_signout_work() {
        let env = TempEnv::new("pkce");
        let refresh_count = Arc::new(AtomicUsize::new(0));
        let token_hits = Arc::clone(&refresh_count);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let hits = Arc::clone(&token_hits);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut hend = None;
                    let mut content_len = 0_usize;
                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if hend.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            hend = Some(pos + 4);
                            let head = String::from_utf8_lossy(&raw[..pos + 4]);
                            for line in head.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(h) = hend
                            && raw.len() >= h + content_len
                        {
                            break;
                        }
                    }

                    let req_str = String::from_utf8_lossy(&raw);
                    let first_line = req_str.lines().next().unwrap_or("");
                    let body = if first_line.starts_with("POST /token") {
                        if req_str.contains("grant_type=authorization_code") {
                            serde_json::json!({
                                "access_token": "acc_initial_1",
                                "refresh_token": "ref_secret_1",
                                "id_token": "id_initial_1",
                                "expires_in": 10
                            })
                            .to_string()
                        } else {
                            let seq = hits.fetch_add(1, Ordering::SeqCst) + 1;
                            serde_json::json!({
                                "access_token": format!("acc_refreshed_{seq}"),
                                "id_token": format!("id_refreshed_{seq}"),
                                "expires_in": 3600
                            })
                            .to_string()
                        }
                    } else if first_line.starts_with("GET /userinfo") {
                        serde_json::json!({
                            "sub": "10987654321",
                            "email": "alex@operon.dev",
                            "name": "Alex Mercer",
                            "picture": "https://example.com/avatar.png"
                        })
                        .to_string()
                    } else if first_line.starts_with("GET /tokeninfo") {
                        serde_json::json!({
                            "sub": "10987654321",
                            "email": "alex@operon.dev",
                            "aud": "test-client-id",
                            "exp": "9999999999"
                        })
                        .to_string()
                    } else {
                        "{}".to_string()
                    };

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let http = ProviderHttpClient::new();
        let token_store = Arc::new(MemoryTokenStore::default());
        let recorded_challenge = Arc::new(StdMutex::new(None));
        let browser = Arc::new(MockBrowser {
            http: http.client().clone(),
            recorded_verifier_challenge: Arc::clone(&recorded_challenge),
        });
        let endpoints = GoogleOAuthEndpoints {
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_url: format!("http://{addr}/token"),
            userinfo_url: format!("http://{addr}/userinfo"),
            revoke_url: format!("http://{addr}/revoke"),
            tokeninfo_url: format!("http://{addr}/tokeninfo"),
            firebase_signin_url: format!("http://{addr}/firebase-signin"),
            firebase_token_url: format!("http://{addr}/firebase-token"),
        };

        let mgr = Arc::new(GoogleAuthManager::new(
            env.config.clone(),
            http,
            token_store.clone(),
            browser,
            endpoints,
        ));

        assert!(!mgr.status().await.unwrap().signed_in);

        let status = mgr
            .sign_in(Some(OAuthClientOverride {
                client_id: Some("test-client-id".into()),
                client_secret: None,
            }))
            .await
            .expect("sign_in succeeds");
        assert!(status.signed_in);
        assert_eq!(status.account.as_ref().unwrap().sub, "10987654321");
        assert!(recorded_challenge.lock().unwrap().is_some());
        assert_eq!(
            token_store.load_refresh_token().unwrap().as_deref(),
            Some("ref_secret_1")
        );

        // Save client_id in config.json for refresh calls without explicit override.
        let mut app_cfg = env.config.load_app().await.unwrap();
        app_cfg.sync.google_client_id = "test-client-id".into();
        env.config.save_app(app_cfg).await.unwrap();

        // Initial token had `expires_in: 10` (< 60s margin), so concurrent callers trigger ONE single-flight refresh.
        let (tok_a, tok_b) =
            tokio::try_join!(mgr.get_valid_access_token(), mgr.get_valid_id_token()).unwrap();
        assert_eq!(tok_a, "acc_refreshed_1");
        assert_eq!(tok_b, "id_refreshed_1");
        assert_eq!(refresh_count.load(Ordering::SeqCst), 1);

        let claims = mgr.verify_id_token(&tok_b).await.expect("verify_id_token");
        assert_eq!(claims.sub, "10987654321");

        let signed_out = mgr.sign_out().await.expect("sign_out");
        assert!(!signed_out.signed_in);
        assert!(token_store.load_refresh_token().unwrap().is_none());
        assert!(
            env.config
                .load_profile_raw()
                .await
                .unwrap()
                .google_account
                .is_none()
        );
    }

    #[tokio::test]
    async fn firebase_session_exchanges_caches_refreshes_and_clears_on_signout() {
        let env = TempEnv::new("firebase");
        let signin_hits = Arc::new(AtomicUsize::new(0));
        let refresh_hits = Arc::new(AtomicUsize::new(0));
        let s_hits = Arc::clone(&signin_hits);
        let r_hits = Arc::clone(&refresh_hits);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let s_hits = Arc::clone(&s_hits);
                let r_hits = Arc::clone(&r_hits);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut hend = None;
                    let mut content_len = 0_usize;
                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if hend.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            hend = Some(pos + 4);
                            let head = String::from_utf8_lossy(&raw[..pos + 4]);
                            for line in head.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(h) = hend
                            && raw.len() >= h + content_len
                        {
                            break;
                        }
                    }

                    let req_str = String::from_utf8_lossy(&raw);
                    let first_line = req_str.lines().next().unwrap_or("");
                    let body = if first_line.starts_with("POST /token") {
                        serde_json::json!({
                            "access_token": "g_acc",
                            "id_token": "g_id_tok",
                            "expires_in": 3600
                        })
                        .to_string()
                    } else if first_line.starts_with("POST /firebase-signin") {
                        let n = s_hits.fetch_add(1, Ordering::SeqCst) + 1;
                        serde_json::json!({
                            "localId": "fb_uid_99",
                            "idToken": format!("fb_id_{n}"),
                            "refreshToken": format!("fb_rt_{n}"),
                            "expiresIn": "3600"
                        })
                        .to_string()
                    } else if first_line.starts_with("POST /firebase-token") {
                        let n = r_hits.fetch_add(1, Ordering::SeqCst) + 1;
                        serde_json::json!({
                            "user_id": "fb_uid_99",
                            "id_token": format!("fb_id_ref_{n}"),
                            "refresh_token": format!("fb_rt_ref_{n}"),
                            "expires_in": "3600"
                        })
                        .to_string()
                    } else {
                        "{}".to_string()
                    };

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let mut app_cfg = env.config.load_app().await.unwrap();
        app_cfg.sync.google_client_id = "cid".into();
        app_cfg.sync.firebase_database_url = format!("http://{addr}/rtdb");
        env.config.save_app(app_cfg).await.unwrap();

        let http = ProviderHttpClient::new();
        let token_store = Arc::new(MemoryTokenStore::new(Some("g_ref".into())));
        let browser = Arc::new(MockBrowser {
            http: http.client().clone(),
            recorded_verifier_challenge: Arc::new(StdMutex::new(None)),
        });
        let endpoints = GoogleOAuthEndpoints {
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_url: format!("http://{addr}/token"),
            userinfo_url: format!("http://{addr}/userinfo"),
            revoke_url: format!("http://{addr}/revoke"),
            tokeninfo_url: format!("http://{addr}/tokeninfo"),
            firebase_signin_url: format!("http://{addr}/firebase-signin"),
            firebase_token_url: format!("http://{addr}/firebase-token"),
        };
        let mgr = GoogleAuthManager::new(env.config.clone(), http, token_store, browser, endpoints);

        // First call exchanges Google id_token -> Firebase session (cached across repeat calls).
        let fb1 = mgr
            .exchange_google_id_token_for_firebase("test_key", "g_id_tok")
            .await
            .expect("exchange");
        assert_eq!(fb1.uid, "fb_uid_99");
        assert_eq!(fb1.id_token, "fb_id_1");
        assert_eq!(signin_hits.load(Ordering::SeqCst), 1);

        let fb2 = mgr
            .refresh_firebase_session("test_key", fb1.refresh_token.as_deref().unwrap())
            .await
            .expect("refresh");
        assert_eq!(fb2.uid, "fb_uid_99");
        assert_eq!(fb2.id_token, "fb_id_ref_1");
        assert_eq!(refresh_hits.load(Ordering::SeqCst), 1);

        // Cache + sign_out clearing works cleanly.
        *mgr.firebase_cache.write().await = Some(fb2);
        let _ = mgr.sign_out().await.unwrap();
        assert!(mgr.firebase_cache.read().await.is_none());
    }
}
