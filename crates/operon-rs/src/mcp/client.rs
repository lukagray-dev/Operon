//! MCP protocol session lifecycle and bounded requests over configured transports.

use std::time::Duration;

use rmcp::service::{ClientInitializeError, RoleClient, RunningService, ServiceError, ServiceExt};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::auth::AuthClient;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};

use crate::config::{
    ConfigStore,
    schema::{McpServerConfig, McpTransport},
};

use super::{oauth, transport};

pub(crate) type Client = RunningService<RoleClient, ()>;

/// Bound both the handshake and each subsequent protocol operation.
pub(crate) async fn request<T, E: std::error::Error + 'static>(
    operation: &str,
    future: impl Future<Output = Result<T, E>>,
) -> Result<T, String> {
    // Transport errors may contain credential-bearing URLs or server responses.
    match tokio::time::timeout(Duration::from_secs(20), future).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            let error: &dyn std::error::Error = &error;
            if error
                .downcast_ref::<ClientInitializeError>()
                .is_some_and(ClientInitializeError::is_authorization_required)
                || error
                    .downcast_ref::<ServiceError>()
                    .is_some_and(ServiceError::is_authorization_required)
            {
                Err(oauth::SIGN_IN_REQUIRED.into())
            } else {
                Err(format!(
                    "MCP {operation} failed. Check the connector configuration or server logs."
                ))
            }
        }
        Err(_) => Err(format!(
            "MCP {operation} timed out. Check that the server is responding."
        )),
    }
}

/// Negotiate an MCP session over the configured connection.
pub(crate) async fn connect(
    store: &ConfigStore,
    id: &str,
    config: &McpServerConfig,
) -> Result<Client, String> {
    connect_with(store, id, config, ()).await
}

/// Reuse the same transports and saved credentials with an inbound event handler.
pub(super) async fn connect_with<H: rmcp::ClientHandler>(
    store: &ConfigStore,
    id: &str,
    config: &McpServerConfig,
    handler: H,
) -> Result<RunningService<RoleClient, H>, String> {
    match config.transport {
        McpTransport::Stdio => {
            let target = store
                .load_app()
                .await
                .map(|app| app.browser.agent_browser_target)
                .unwrap_or_default();
            request(
                "initialization",
                handler.serve(transport::stdio(config, target)?),
            )
            .await
        }
        McpTransport::Http => {
            let endpoint = transport::http_endpoint(config)?;
            let manager = tokio::time::timeout(
                Duration::from_secs(20),
                oauth::authorized_manager(store, id, config),
            )
            .await
            .map_err(|_| "Checking MCP authorization timed out.")??;
            if let Some(manager) = manager {
                let auth = AuthClient::new(transport::http_client(config)?, manager);
                let transport = StreamableHttpClientTransport::with_client(
                    auth,
                    StreamableHttpClientTransportConfig::with_uri(endpoint.as_str()),
                );
                request("initialization", handler.serve(transport)).await
            } else {
                request(
                    "initialization",
                    handler.serve(transport::http(config, &endpoint)?),
                )
                .await
            }
        }
        McpTransport::Skills => {
            Err("This connector provides skills only and has no MCP server connection.".into())
        }
    }
}

/// Probe without OAuth credentials so discovery follows the server's own challenge.
pub(super) async fn authorization_challenge(config: &McpServerConfig) -> Result<String, String> {
    let endpoint = transport::http_endpoint(config)?;
    let host = endpoint.host_str().expect("validated HTTP host");
    let client_transport = transport::http(config, &endpoint)?;
    match tokio::time::timeout(Duration::from_secs(20), ().serve(client_transport)).await {
        Ok(Ok(_)) => Err("This connector accepts connections without browser sign-in. Use Test Connection to verify it.".into()),
        Ok(Err(error)) => match error.auth_challenge() {
            Some(challenge) if challenge
                .split(',')
                .filter_map(|part| part.split_ascii_whitespace().next())
                .any(|scheme| scheme.eq_ignore_ascii_case("bearer")) => Ok(challenge.to_owned()),
            Some(_) => Err(no_oauth_challenge(host)),
            None => Err(sign_in_probe_failure(&error, host)),
        },
        Err(_) => Err("The MCP server did not respond to the sign-in probe.".into()),
    }
}

fn no_oauth_challenge(host: &str) -> String {
    format!(
        "{host} requested authentication without a supported OAuth challenge. Check the publisher’s authentication instructions."
    )
}

/// Classify typed SDK failures. Only expose the host and status code since
/// transport errors can include private query parameters and response bodies.
fn sign_in_probe_failure(error: &ClientInitializeError, host: &str) -> String {
    let transport = match error {
        ClientInitializeError::LegacyFallbackFailed { fallback, .. } => {
            return sign_in_probe_failure(fallback, host);
        }
        ClientInitializeError::TransportError { error, .. } => error
            .error
            .downcast_ref::<StreamableHttpError<reqwest::Error>>(),
        _ => None,
    };
    let status = match transport {
        Some(StreamableHttpError::Client(error)) if error.is_timeout() => {
            return format!("The connection to {host} timed out during sign-in.");
        }
        Some(StreamableHttpError::Client(error)) if error.is_connect() => {
            return format!(
                "Couldn’t reach {host}. Check the endpoint URL and your network connection."
            );
        }
        Some(StreamableHttpError::Client(error)) => error.status().map(|status| status.as_u16()),
        Some(StreamableHttpError::HttpStatus(error)) => Some(error.status),
        // rmcp uses this status prefix for non-success responses without
        // a typed status. Read the number without displaying the response body.
        Some(StreamableHttpError::UnexpectedServerResponse(detail)) => detail
            .strip_prefix("HTTP ")
            .and_then(|rest| rest.split_ascii_whitespace().next())
            .and_then(|code| code.parse::<u16>().ok()),
        _ => None,
    };
    match status {
        Some(401 | 403) => no_oauth_challenge(host),
        Some(300..=399) => format!(
            "{host} redirected the sign-in probe. Use the publisher’s direct MCP endpoint URL."
        ),
        Some(code) => format!(
            "{host} returned HTTP {code} during sign-in. Check the connector’s endpoint and server status."
        ),
        None => format!(
            "The MCP handshake with {host} failed before sign-in. Use Test Connection to check the endpoint."
        ),
    }
}

/// Retrieve the complete tool catalog, using the same protocol path for Work and Settings.
pub(crate) async fn discover(client: &Client) -> Result<Vec<rmcp::model::Tool>, String> {
    if client
        .peer_info()
        .is_some_and(|info| info.capabilities.tools.is_some())
    {
        let mut tools = request("tool discovery", client.list_all_tools()).await?;
        // Connector delivery belongs to the host. A model cannot use the
        // reserved reply operation to choose a different destination.
        tools.retain(|tool| {
            tool.name != super::inbound::REPLY_TOOL && tool.name != crate::cron::delivery::SEND_TOOL
        });
        Ok(tools)
    } else {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

    fn connector(url: &str) -> McpServerConfig {
        serde_json::from_value(json!({"enabled": true, "transport": "http", "url": url})).unwrap()
    }

    async fn probe_response(response: &'static str) -> Result<String, String> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://{}/mcp?key=private-query",
            listener.local_addr().unwrap()
        );
        let fixture = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                // Consume the entire POST before replying so the test exercises
                // the actual SDK response handling, including startup fallbacks.
                let mut socket = BufReader::new(socket);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if socket.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                socket.read_exact(&mut vec![0; length]).await.unwrap();
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let result = authorization_challenge(&connector(&endpoint)).await;
        fixture.abort();
        result
    }

    #[tokio::test]
    async fn distinguishes_bearer_challenges_from_missing_and_unsupported_challenges() {
        let challenge = probe_response("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer resource_metadata=\"/.well-known/oauth-protected-resource\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
        assert!(challenge.starts_with("Bearer "));
        for response in [
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"fixture\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ] {
            assert!(
                probe_response(response)
                    .await
                    .unwrap_err()
                    .contains("without a supported OAuth challenge")
            );
        }
    }

    #[tokio::test]
    async fn reports_connection_redirect_and_server_failures_without_revealing_secrets() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://{}/mcp?key=private-query",
            listener.local_addr().unwrap()
        );
        drop(listener);
        let error = authorization_challenge(&connector(&endpoint))
            .await
            .unwrap_err();
        assert!(error.contains("reach 127.0.0.1"), "{error}");
        assert!(!error.contains("private-query"));

        for (response, expected) in [
            (
                "HTTP/1.1 302 Found\r\nLocation: https://example.com/private-redirect\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "redirected",
            ),
            (
                "HTTP/1.1 404 Not Found\r\nContent-Length: 14\r\nConnection: close\r\n\r\nprivate-secret",
                "HTTP 404",
            ),
            (
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP 503",
            ),
        ] {
            let error = probe_response(response).await.unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("private"));
        }
    }

    #[tokio::test]
    async fn rejects_retired_proxy_urls_before_probing() {
        for url in [
            "https://SERVER.SMITHERY.AI./@faithk7/gmail-mcp/mcp",
            "https://gmail.run.tools/mcp",
            "https://run.tools/mcp",
        ] {
            assert!(
                authorization_challenge(&connector(url))
                    .await
                    .unwrap_err()
                    .contains("retired")
            );
        }
        for url in [
            "https://www.smithery.ai/mcp",
            "https://fake.run.tools.example/mcp?url=server.smithery.ai",
        ] {
            assert!(transport::http_endpoint(&connector(url)).is_ok());
        }
    }
}
