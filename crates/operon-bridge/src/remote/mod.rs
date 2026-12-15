//! Cross-device WebSocket Remote Control (Mobile Remote Cockpit <-> Desktop/VS Code).
//!
//! What this module does:
//! - Implements the ONLY WebSocket usage in Operon (`docs/IDEA.md`): connecting
//!   Operon Mobile to the user's online Desktop / VS Code instances through the
//!   stateless `operon-relay` server using Google ID tokens from `operon_rs::sync::oauth`.
//!
//! How it connects:
//! - `protocol.rs` -> shared WebSocket frame envelopes & `RemoteDeviceInfo`.
//! - `relay.rs` -> stateless zero-DB Google `sub` WebSocket router (run via `operon-relay`).
//! - `client.rs` -> Mobile Remote Cockpit client (`remote.*` + transparent Work RPC proxy).
//! - `host.rs` -> Desktop / VS Code outbound relay listener.

pub mod client;
pub mod host;
pub mod protocol;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod relay;

use operon_rs::config::schema::AppConfig;
use serde::{Deserialize, Serialize};

use self::protocol::RemoteDeviceInfo;

/// Environment variable overriding the Remote Control WebSocket relay URL (`wss://...` or `ws://...`).
pub const REMOTE_RELAY_URL_ENV: &str = "OPERON_RELAY_URL";

/// Status payload returned by `remote.status`.
///
/// Mirrors `RemoteStatusResult` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteStatusResult {
    /// Whether Mobile is currently paired with an active remote `device_id`.
    pub connected: bool,
    /// Connected remote `device_id`, or `null`.
    pub device_id: Option<String>,
    /// Full device metadata for the connected host, if known.
    pub device: Option<RemoteDeviceInfo>,
    /// Whether a relay WebSocket URL is configured locally.
    pub relay_configured: bool,
}

/// Resolves the configured `operon-relay` WebSocket URL (`OPERON_RELAY_URL` ->
/// `config.sync.remote_relay_url` -> compile-time `option_env!`).
#[must_use]
pub fn resolve_relay_url(app_cfg: &AppConfig) -> Option<String> {
    std::env::var(REMOTE_RELAY_URL_ENV)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let cfg = app_cfg.sync.remote_relay_url.trim();
            (!cfg.is_empty()).then(|| cfg.to_string())
        })
        .or_else(|| {
            option_env!("OPERON_RELAY_URL")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .filter(|url| url.starts_with("wss://") || url.starts_with("ws://"))
}

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use operon_rs::config::OperonPaths;
    use operon_rs::config::schema::{GoogleAccountProfile, HostKind};
    use operon_rs::error::Result as EngineResult;
    use operon_rs::sync::oauth::{GoogleOAuthEndpoints, MemoryTokenStore, OAuthBrowserLauncher};
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Mutex as AsyncMutex;
    use ulid::Ulid;

    use crate::remote::host::spawn_remote_host_loop;
    use crate::remote::relay::run_relay_server;
    use crate::transport::{CallbackSink, RpcSink};
    use crate::{BridgeState, RpcRouter};

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(label: &str) -> Self {
            Self(std::env::temp_dir().join(format!("operon-remote-{label}-{}", Ulid::new())))
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct DummyBrowser;
    impl OAuthBrowserLauncher for DummyBrowser {
        fn open_url(&self, _url: &str) -> EngineResult<()> {
            Ok(())
        }
    }

    async fn spawn_mock_google_token_and_info() -> (String, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut hend = None;
                    let mut clen = 0_usize;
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
                                    clen = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(h) = hend
                            && raw.len() >= h + clen
                        {
                            break;
                        }
                    }
                    let req = String::from_utf8_lossy(&raw);
                    let first = req.lines().next().unwrap_or("");
                    let body = if first.starts_with("POST /token") {
                        json!({
                            "access_token": "mock_acc",
                            "id_token": "valid_id_tok_sub_42",
                            "expires_in": 3600
                        })
                        .to_string()
                    } else if first.starts_with("GET /tokeninfo") {
                        json!({
                            "sub": "sub_42",
                            "email": "remote@operon.dev",
                            "aud": "cid",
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
        (
            format!("http://{addr}/token"),
            format!("http://{addr}/tokeninfo"),
        )
    }

    async fn spawn_mock_llm_approval_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let turn_seq = Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let seq = Arc::clone(&turn_seq);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut hend = None;
                    let mut clen = 0_usize;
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
                                    clen = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(h) = hend
                            && raw.len() >= h + clen
                        {
                            break;
                        }
                    }
                    let head = String::from_utf8_lossy(&raw);
                    if head.starts_with("GET ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                            .await;
                        return;
                    }
                    let idx = seq.fetch_add(1, Ordering::SeqCst);
                    let body = if idx == 0 {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_rem_1\",\"type\":\"function\",\"function\":{\"name\":\"run_command\",\"arguments\":\"{\\\"command\\\":\\\"echo hi\\\"}\"}}]}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    } else {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"Remote task done.\"}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        format!("http://{addr}/v1")
    }

    #[tokio::test]
    async fn mobile_remote_cockpit_discovers_connects_proxies_work_and_approvals_end_to_end() {
        let host_dir = TempRoot::new("host");
        let client_dir = TempRoot::new("client");
        let (token_url, tokeninfo_url) = spawn_mock_google_token_and_info().await;
        let llm_base = spawn_mock_llm_approval_server().await;

        let relay_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let relay_addr = relay_listener.local_addr().unwrap();
        let relay_task = tokio::spawn(run_relay_server(relay_listener, tokeninfo_url.clone()));
        let relay_ws = format!("ws://{relay_addr}");

        let endpoints = GoogleOAuthEndpoints {
            token_url: token_url.clone(),
            tokeninfo_url: tokeninfo_url.clone(),
            ..GoogleOAuthEndpoints::default()
        };

        let host_state = BridgeState::init_with_oauth(
            OperonPaths::from_root(&host_dir.0),
            Arc::new(MemoryTokenStore::new(Some("host_ref".into()))),
            Arc::new(DummyBrowser),
            endpoints.clone(),
        )
        .unwrap();
        let client_state = BridgeState::init_with_oauth(
            OperonPaths::from_root(&client_dir.0),
            Arc::new(MemoryTokenStore::new(Some("client_ref".into()))),
            Arc::new(DummyBrowser),
            endpoints,
        )
        .unwrap();

        for (st, configure_llm) in [(&host_state, true), (&client_state, false)] {
            let mut app = st.config.load_app().await.unwrap();
            app.sync.google_client_id = "cid".into();
            app.sync.remote_relay_url = relay_ws.clone();
            app.sync.remote_enabled = true;
            st.config.save_app(app).await.unwrap();

            let mut prof = st.config.load_profile_raw().await.unwrap();
            prof.google_account = Some(GoogleAccountProfile {
                sub: "sub_42".into(),
                email: "remote@operon.dev".into(),
                name: "Remote User".into(),
                avatar_url: String::new(),
            });
            if configure_llm {
                let openai = prof.providers.get_mut("openai").unwrap();
                openai.api_key = "sk-remote".into();
                openai.base_url = llm_base.clone();
                openai.enabled = true;
                prof.defaults.work_provider = "openai".into();
                prof.defaults.work_model = "gpt-4o".into();
            }
            st.config.save_profile(prof).await.unwrap();
        }

        let host_router = RpcRouter::new(Arc::clone(&host_state));
        let host_loop = spawn_remote_host_loop(host_router, HostKind::Desktop);

        let client_events: Arc<AsyncMutex<Vec<Value>>> = Arc::new(AsyncMutex::new(Vec::new()));
        let events_sink_vec = Arc::clone(&client_events);
        let client_sink: Arc<dyn RpcSink> = Arc::new(CallbackSink::new(move |frame: &str| {
            if let Ok(parsed) = serde_json::from_str::<Value>(frame)
                && let Ok(mut guard) = events_sink_vec.try_lock()
            {
                guard.push(parsed);
            }
            Ok(())
        }));
        let client_router = RpcRouter::new(Arc::clone(&client_state));
        client_router.set_sink(client_sink);

        // Wait until Desktop host finishes registering on relay.
        let mut discovered_id = None;
        for _ in 0..30 {
            let resp: Value = serde_json::from_str(
                &client_router
                    .handle_json_str(
                        r#"{"jsonrpc":"2.0","id":1,"method":"remote.devices","params":{}}"#,
                    )
                    .await
                    .unwrap(),
            )
            .unwrap();
            if let Some(arr) = resp["result"]["devices"].as_array()
                && !arr.is_empty()
            {
                discovered_id = arr[0]["device_id"].as_str().map(str::to_string);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let target_device_id = discovered_id.expect("expected Desktop host on relay");

        let conn_resp: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "remote.connect",
                        "params": { "device_id": target_device_id }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(conn_resp["result"]["connected"], true);

        // Local Research session stays strictly local on Mobile!
        let local_res: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":3,"method":"session.create","params":{"mode":"research","host":"mobile"}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let res_id = local_res["result"]["session"]["id"].as_str().unwrap();
        assert!(res_id.starts_with("res_"));
        assert!(host_state.session_store.load_bundle(res_id).await.is_err());

        // Work session proxies to Desktop host!
        let remote_wrk: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":4,"method":"session.create","params":{"mode":"work","host":"mobile"}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let wrk_id = remote_wrk["result"]["session"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(wrk_id.starts_with("wrk_"));
        assert!(host_state.session_store.load_bundle(&wrk_id).await.is_ok());

        // Send Work turn -> triggers ApprovalRequired on Desktop -> streams to Mobile CallbackSink -> approve!
        let send_resp: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 5,
                        "method": "session.send",
                        "params": { "session_id": wrk_id, "text": "Run echo", "provider": "openai", "model": "gpt-4o" }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(send_resp["result"]["accepted"], true);

        let mut approval_req_id = None;
        for _ in 0..50 {
            {
                let guard = client_events.lock().await;
                for ev in guard.iter() {
                    if ev["method"] == "session.event"
                        && ev["params"]["event"]["type"] == "ApprovalRequired"
                    {
                        approval_req_id = ev["params"]["event"]["request_id"]
                            .as_str()
                            .map(str::to_string);
                        break;
                    }
                }
            }
            if approval_req_id.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        let req_id = approval_req_id.expect("expected streamed ApprovalRequired on Mobile");

        let approve_resp: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 6,
                        "method": "approval.respond",
                        "params": { "session_id": wrk_id, "request_id": req_id, "decision": "allow" }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(approve_resp["result"]["ok"], true);

        let mut saw_done = false;
        for _ in 0..50 {
            {
                let guard = client_events.lock().await;
                if guard.iter().any(|ev| {
                    ev["method"] == "session.event" && ev["params"]["event"]["type"] == "Done"
                }) {
                    saw_done = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(saw_done, "expected remote Done event on Mobile");

        // Killing the Desktop host surfaces -32004 on subsequent remote calls.
        host_loop.abort();
        let _ = host_state
            .broadcast_sink
            .remove_remote_sink("remote_host")
            .await;
        // Wait briefly for relay disconnect cleanup.
        tokio::time::sleep(Duration::from_millis(120)).await;

        let offline_resp: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 7,
                        "method": "session.get",
                        "params": { "session_id": wrk_id }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(offline_resp["error"]["code"], -32004);

        relay_task.abort();
    }
}
