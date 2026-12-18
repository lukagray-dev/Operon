//! Interactive OAuth for saved Streamable HTTP connectors.
//!
//! The MCP SDK owns discovery, registration, PKCE, issuer validation and refresh.
//! Operon owns the browser callback and keeps tokens in the host's OS keyring.

mod callback;
mod credentials;
#[cfg(test)]
mod tests;

use std::time::Duration;

use rmcp::transport::auth::{
    AuthorizationManager, AuthorizationRequest, AuthorizationSession, CredentialStore,
};
use tokio::net::TcpListener;
use url::Url;

use crate::config::{
    ConfigStore,
    schema::{McpServerConfig, McpTransport},
};
use crate::sync::oauth::{DesktopBrowserLauncher, OAuthBrowserLauncher};

use self::credentials::KeyringCredentials;

pub const SIGN_IN_REQUIRED: &str =
    "This MCP server requires authorization. Open Connector Settings and select Sign in.";

/// An explicitly configured Authorization header keeps its existing precedence.
fn uses_manual_auth(config: &McpServerConfig) -> bool {
    config
        .headers
        .iter()
        .flatten()
        .any(|(name, value)| name.eq_ignore_ascii_case("authorization") && !value.trim().is_empty())
}

fn oauth_endpoint(config: &McpServerConfig) -> Option<Url> {
    let url = Url::parse(config.url.as_deref()?).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

/// Return an SDK manager for an already-authorized connector. The transport can
/// then refresh credentials before requests as needed, without opening a browser.
pub(super) async fn authorized_manager(
    store: &ConfigStore,
    id: &str,
    config: &McpServerConfig,
) -> Result<Option<AuthorizationManager>, String> {
    if uses_manual_auth(config) {
        return Ok(None);
    }
    let Some(endpoint) = oauth_endpoint(config) else {
        return Ok(None);
    };
    let credentials = KeyringCredentials::new(store, id, &endpoint);
    // Check local credentials first. Public connectors must not make OAuth
    // discovery requests every time they are loaded.
    let guard = credentials
        .acquire_refresh_guard()
        .await
        .map_err(|_| "Could not unlock MCP credentials.")?;
    if !credentials
        .load()
        .await
        .ok()
        .flatten()
        .is_some_and(|entry| entry.token_response.is_some())
    {
        return Ok(None);
    }
    let mut manager = AuthorizationManager::new(endpoint.as_str())
        .await
        .map_err(|_| "Could not initialize MCP authorization.")?;
    manager.set_credential_store(credentials);
    let initialized = manager.initialize_from_store().await.map_err(
        |_| "Could not check saved MCP authorization. Check the connection or sign in again.",
    )?;
    drop(guard);
    if initialized {
        Ok(Some(manager))
    } else {
        Err(SIGN_IN_REQUIRED.into())
    }
}

/// Run a user-initiated, bounded browser consent flow against a saved connector.
pub async fn sign_in(store: &ConfigStore, id: &str) -> Result<(), String> {
    tokio::time::timeout(Duration::from_secs(100), sign_in_inner(store, id))
        .await
        .map_err(|_| {
            "MCP sign-in timed out. You can try again from Connector Settings.".to_owned()
        })?
}

async fn sign_in_inner(store: &ConfigStore, id: &str) -> Result<(), String> {
    let config = store
        .load_mcp()
        .await
        .map_err(|err| err.to_string())?
        .servers
        .remove(id)
        .ok_or("Save this connector before signing in.")?;
    if config.transport != McpTransport::Http {
        return Err("Browser sign-in is available for Streamable HTTP connectors.".into());
    }
    super::transport::http_endpoint(&config)?;
    if uses_manual_auth(&config) {
        return Err(
            "Remove the manual Authorization header and save before using browser sign-in.".into(),
        );
    }
    let endpoint = oauth_endpoint(&config).ok_or("Browser sign-in requires an HTTPS MCP endpoint without embedded credentials or a fragment.")?;
    let credentials = KeyringCredentials::new(store, id, &endpoint);
    let _signin = credentials.try_signin_lock()?;
    let challenge = super::client::authorization_challenge(&config).await?;
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| "Could not start the local sign-in callback.")?;
    let redirect = format!(
        "http://127.0.0.1:{}/callback",
        listener
            .local_addr()
            .map_err(|_| "Could not read the sign-in callback address.")?
            .port()
    );

    let mut manager = AuthorizationManager::new(endpoint.as_str())
        .await
        .map_err(|_| "Could not initialize MCP authorization.")?;
    let metadata = manager
        .resolve_metadata_from_challenge(Some(&challenge))
        .await
        .map_err(|_| "Could not discover this server’s OAuth configuration.")?;
    manager.set_metadata(metadata.metadata);
    manager.set_credential_store(credentials.clone());

    let mut request = AuthorizationRequest::new(&redirect)
        .with_client_name("Operon")
        .with_application_type("native")
        .with_initial_scope_selection();
    // A deployment can publish a client metadata document once and use it on
    // supporting providers. The SDK falls back to native dynamic registration.
    if let Ok(metadata_url) = std::env::var("OPERON_MCP_OAUTH_CLIENT_METADATA_URL") {
        request = request.with_client_metadata_url(metadata_url);
    }
    let session = AuthorizationSession::new(manager, request).await
        .map_err(|_| "Could not register Operon with this OAuth provider. It may require a pre-registered client.")?;
    let consent_url = Url::parse(session.get_authorization_url())
        .map_err(|_| "The OAuth provider returned an invalid consent URL.")?;
    let state = consent_url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .map(|(_, value)| value.into_owned())
        .ok_or("OAuth consent did not include state.")?;
    DesktopBrowserLauncher
        .open_url(consent_url.as_str())
        .map_err(|_| "Could not open the browser for MCP sign-in.")?;

    let (mut socket, callback_url) = callback::receive(&listener, &redirect, &state).await?;
    // An edit or deletion during consent must not authorize a different endpoint.
    let current = store.load_mcp().await.map_err(|err| err.to_string())?;
    if current.servers.get(id) != Some(&config) {
        callback::respond(&mut socket, false).await;
        return Err("The connector changed during sign-in. Save it and try again.".into());
    }
    let _guard = credentials
        .acquire_refresh_guard()
        .await
        .map_err(|_| "Could not unlock MCP credentials.")?;
    let result = session.handle_callback_url(callback_url.as_str()).await;
    callback::respond(&mut socket, result.is_ok()).await;
    result.map_err(|error| match error {
        rmcp::transport::auth::AuthError::CredentialStoreError(_) => {
            "Could not save authorization in the system keyring."
        }
        _ => "The MCP OAuth provider rejected sign-in. Retry from Connector Settings.",
    })?;
    Ok(())
}
