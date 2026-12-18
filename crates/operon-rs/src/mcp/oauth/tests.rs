//! Exercise the browser callback, SDK token exchange, and authenticated MCP request.

use std::sync::{Arc, Mutex};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rmcp::service::ServiceExt;
use rmcp::transport::{
    StreamableHttpClientTransport,
    auth::{AuthClient, InMemoryCredentialStore},
    streamable_http_client::StreamableHttpClientTransportConfig,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::*;

async fn serve_fixture(socket: TcpStream, expected_pkce: Arc<Mutex<String>>) {
    let mut socket = BufReader::new(socket);
    let mut request = String::new();
    socket.read_line(&mut request).await.unwrap();
    let path = request.split_whitespace().nth(1).unwrap();
    let mut length = 0;
    let mut bearer = false;
    loop {
        let mut header = String::new();
        if socket.read_line(&mut header).await.unwrap() == 0 || header == "\r\n" {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap();
            } else if name.eq_ignore_ascii_case("authorization") {
                bearer = value.trim() == "Bearer refreshed";
            }
        }
    }
    let mut bytes = vec![0; length];
    socket.read_exact(&mut bytes).await.unwrap();
    let (status, body) = match path {
        "/register" => {
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["application_type"], "native");
            assert_eq!(body["token_endpoint_auth_method"], "none");
            (
                "201 Created",
                json!({"client_id":"fixture", "redirect_uris":body["redirect_uris"]}).to_string(),
            )
        }
        "/token" => {
            let form: std::collections::HashMap<_, _> =
                url::form_urlencoded::parse(&bytes).collect();
            let payload = match form["grant_type"].as_ref() {
                "authorization_code" => {
                    let challenge =
                        URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes()));
                    assert_eq!(challenge, *expected_pkce.lock().unwrap());
                    assert_eq!(form["code"], "fixture-code");
                    json!({"access_token":"initial","refresh_token":"refresh","token_type":"Bearer","expires_in":0})
                }
                "refresh_token" => {
                    assert_eq!(form["refresh_token"], "refresh");
                    json!({"access_token":"refreshed","refresh_token":"rotated","token_type":"Bearer","expires_in":3600})
                }
                _ => panic!("unexpected grant type"),
            };
            ("200 OK", payload.to_string())
        }
        "/mcp" => {
            assert!(bearer, "MCP requests must use the refreshed token");
            let msg: Value = serde_json::from_slice(&bytes).unwrap();
            match msg["method"].as_str() {
                Some("initialize") => ("200 OK", json!({
                    "jsonrpc":"2.0","id":msg["id"],"result":{
                        "protocolVersion":"2025-03-26","serverInfo":{"name":"fixture","version":"1"},
                        "capabilities":{"tools":{}}
                    }
                }).to_string()),
                Some("tools/list") => ("200 OK", json!({
                    "jsonrpc":"2.0","id":msg["id"],"result":{
                        "tools":[{"name":"lookup","inputSchema":{"type":"object"}}]
                    }
                }).to_string()),
                Some("notifications/initialized") => ("202 Accepted", "".into()),
                _ => ("200 OK", json!({"jsonrpc":"2.0","id":msg["id"],"error":{"code":-32601,"message":"Unknown method"}}).to_string()),
            }
        }
        _ => ("404 Not Found", "{}".into()),
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(response.as_bytes()).await.unwrap();
}

use tokio::net::TcpStream;

#[tokio::test]
async fn browser_callback_exchanges_pkce_code_and_reuses_refreshed_credentials() {
    let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let endpoint = format!("{origin}/mcp");
    let expected_pkce = Arc::new(Mutex::new(String::new()));
    let server_challenge = expected_pkce.clone();
    let fixture = tokio::spawn(async move {
        while let Ok((socket, _)) = server.accept().await {
            tokio::spawn(serve_fixture(socket, server_challenge.clone()));
        }
    });

    let callback_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let redirect = format!(
        "http://{}/callback",
        callback_listener.local_addr().unwrap()
    );
    let metadata = || {
        serde_json::from_value(json!({
        "issuer": origin, "authorization_endpoint": format!("{origin}/authorize"),
        "token_endpoint": format!("{origin}/token"), "registration_endpoint": format!("{origin}/register"),
        "response_types_supported": ["code"], "code_challenge_methods_supported":["S256"]
    })).unwrap()
    };
    let credentials = InMemoryCredentialStore::new();
    let mut manager = AuthorizationManager::new_allowing_private_addresses(&endpoint)
        .await
        .unwrap();
    manager.set_metadata(metadata());
    manager.set_credential_store(credentials.clone());
    let request = AuthorizationRequest::new(&redirect).with_application_type("native");
    let session = AuthorizationSession::new(manager, request)
        .await
        .unwrap_or_else(|(_, error)| panic!("{error}"));
    let consent = Url::parse(session.get_authorization_url()).unwrap();
    let query = consent
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(query["code_challenge_method"], "S256");
    *expected_pkce.lock().unwrap() = query["code_challenge"].to_string();
    let mut valid = Url::parse(&redirect).unwrap();
    valid
        .query_pairs_mut()
        .append_pair("code", "fixture-code")
        .append_pair("state", &query["state"])
        .append_pair("iss", &origin);
    let bad = format!("{redirect}?code=unknown&state=wrong");
    let browser = tokio::spawn(async move {
        let response = reqwest::get(bad).await.unwrap();
        assert_eq!(response.status(), 400);
        let response = reqwest::get(valid).await.unwrap();
        assert_eq!(response.status(), 200);
    });
    let (mut socket, callback_url) = tokio::time::timeout(
        Duration::from_secs(5),
        callback::receive(&callback_listener, &redirect, &query["state"]),
    )
    .await
    .unwrap()
    .unwrap();
    session
        .handle_callback_url(callback_url.as_str())
        .await
        .unwrap();
    callback::respond(&mut socket, true).await;
    browser.await.unwrap();

    // A fresh SDK manager represents the next connection after browser sign-in.
    let mut manager = AuthorizationManager::new_allowing_private_addresses(&endpoint)
        .await
        .unwrap();
    manager.set_metadata(metadata());
    manager.set_credential_store(credentials.clone());
    assert!(manager.initialize_from_store().await.unwrap());
    let auth = AuthClient::new(reqwest::Client::new(), manager);
    let transport = StreamableHttpClientTransport::with_client(
        auth,
        StreamableHttpClientTransportConfig::with_uri(endpoint),
    );
    let client = tokio::time::timeout(Duration::from_secs(5), ().serve(transport))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        super::super::client::discover(&client).await.unwrap()[0].name,
        "lookup"
    );
    let token = serde_json::to_value(credentials.load().await.unwrap().unwrap()).unwrap();
    assert_eq!(token["token_response"]["refresh_token"], "rotated");
    fixture.abort();
}
