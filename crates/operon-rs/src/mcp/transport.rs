//! Build the connection that carries MCP messages. The client handles the handshake.

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};

use crate::config::schema::{AgentBrowserTarget, McpServerConfig};

/// Check the actual host, so a direct endpoint with a legacy URL in its
/// path or query stays usable. Smithery retired these proxy domains.
pub(super) fn reject_retired_endpoint(url: &url::Url) -> Result<(), String> {
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    if host == "server.smithery.ai" || host == "run.tools" || host.ends_with(".run.tools") {
        return Err("This Smithery endpoint has been retired. Replace the saved URL with the publisher’s current MCP endpoint.".into());
    }
    Ok(())
}

pub(super) fn http_endpoint(config: &McpServerConfig) -> Result<url::Url, String> {
    let raw = config.url.as_deref().ok_or("Missing MCP endpoint URL.")?;
    let url = url::Url::parse(raw).map_err(|_| "The MCP endpoint URL is invalid.")?;
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        return Err("Enter a valid HTTP or HTTPS MCP endpoint URL.".into());
    }
    reject_retired_endpoint(&url)?;
    Ok(url)
}

/// Launch the configured program directly, with its argument vector and environment.
/// Passes `OPERON_BROWSER_TARGET` (`"builtin"` | `"external"`) as a hint unless overridden by the server's own `env`.
pub(super) fn stdio(
    config: &McpServerConfig,
    browser_target: AgentBrowserTarget,
) -> Result<TokioChildProcess, String> {
    let command = config.command.as_deref().ok_or("Missing stdio command.")?;
    let mut process = tokio::process::Command::new(command);
    process.kill_on_drop(true);
    if let Some(args) = &config.args {
        process.args(args);
    }
    let target_str = match browser_target {
        AgentBrowserTarget::Builtin => "builtin",
        AgentBrowserTarget::External => "external",
    };
    let has_explicit_target = config
        .env
        .as_ref()
        .is_some_and(|env| env.contains_key("OPERON_BROWSER_TARGET"));
    if !has_explicit_target {
        process.env("OPERON_BROWSER_TARGET", target_str);
    }
    if let Some(env) = &config.env {
        process.envs(env);
    }
    TokioChildProcess::new(process).map_err(|_| {
        "Could not start the MCP subprocess. Check its command and executable path.".into()
    })
}

/// Build a Streamable HTTP connection using the headers supplied by the owner.
pub(super) fn http(
    config: &McpServerConfig,
    endpoint: &url::Url,
) -> Result<StreamableHttpClientTransport<reqwest::Client>, String> {
    Ok(StreamableHttpClientTransport::with_client(
        http_client(config)?,
        StreamableHttpClientTransportConfig::with_uri(endpoint.as_str()),
    ))
}

/// The MCP endpoint client never forwards credentials through redirects.
pub(super) fn http_client(config: &McpServerConfig) -> Result<reqwest::Client, String> {
    let mut headers = HeaderMap::new();
    for (name, value) in config.headers.iter().flatten() {
        if value.trim().is_empty() {
            // Catalog entries can prefill the names of required headers.
            continue;
        }
        let name = HeaderName::try_from(name.as_str()).map_err(|_| "Invalid MCP header name.")?;
        let mut value = HeaderValue::from_str(value).map_err(|_| "Invalid MCP header value.")?;
        value.set_sensitive(true);
        headers.insert(name, value);
    }
    // A redirect could forward custom credential headers to a different host.
    reqwest::Client::builder()
        .default_headers(headers)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not initialize the MCP HTTP client.".into())
}
