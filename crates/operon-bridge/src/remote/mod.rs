//! Zero-server P2P WebRTC Remote Control (`str0m` + Non-Trickle ICE + Firebase RTDB).
//!
//! Replaces the legacy WebSocket `operon-relay` architecture completely:
//! - `protocol.rs` -> shared presence, SDP signaling, `DcPacket` chunking & `RemoteUiState`.
//! - `ice.rs` -> fast `GATHER_ONCE` Non-Trickle ICE (host + multi-STUN + Desktop UPnP).
//! - `webrtc.rs` -> pure-Rust `str0m` (`rust-crypto`) DataChannel-only peer transport.
//! - `signaling.rs` -> Spark-safe Firebase RTDB REST + short-lived SSE client.
//! - `host.rs` -> Desktop / VS Code / Chrome P2P host & full AnyDesk mirroring sink.
//! - `client.rs` -> Mobile P2P thin controller proxying Work, Research, Settings & UI state.

pub mod client;
pub mod host;
pub mod ice;
pub mod protocol;
pub mod signaling;
pub mod webrtc;

use serde::{Deserialize, Serialize};

use self::protocol::RemoteDeviceInfo;

/// Status payload returned by `remote.status`.
///
/// Mirrors `RemoteStatusResult` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteStatusResult {
    /// Whether Mobile is currently connected to a remote host over P2P WebRTC.
    pub connected: bool,
    /// Connected remote `device_id`, or `null`.
    pub device_id: Option<String>,
    /// Full device metadata for the connected host, if known.
    pub device: Option<RemoteDeviceInfo>,
    /// Active transport identifier (`"webrtc"`).
    pub transport: &'static str,
    /// Whether Firebase Auth/RTDB signaling is configured in this build/config.
    pub p2p_configured: bool,
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use operon_rs::config::OperonPaths;
    use operon_rs::config::schema::{GoogleAccountProfile, HostKind, SessionMode};
    use operon_rs::error::Result as EngineResult;
    use operon_rs::sync::oauth::{GoogleOAuthEndpoints, MemoryTokenStore, OAuthBrowserLauncher};
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::{Mutex as AsyncMutex, mpsc};
    use ulid::Ulid;

    use super::host::{is_allowed_remote_method, spawn_remote_host_loop};
    use super::protocol::RemoteUiState;
    use crate::transport::CallbackSink;
    use crate::{BridgeState, RpcRouter};

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(label: &str) -> Self {
            Self(std::env::temp_dir().join(format!("operon-p2p-{label}-{}", Ulid::new())))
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

    /// Minimal in-memory mock Firebase Auth + RTDB HTTP/SSE server for deterministic E2E tests.
    async fn spawn_mock_firebase_rtdb() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let db: Arc<AsyncMutex<HashMap<String, Value>>> = Arc::new(AsyncMutex::new(HashMap::new()));
        let sse_waiters: Arc<AsyncMutex<HashMap<String, Vec<mpsc::UnboundedSender<Value>>>>> =
            Arc::new(AsyncMutex::new(HashMap::new()));

        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let db = Arc::clone(&db);
                let waiters = Arc::clone(&sse_waiters);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 8192];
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

                    let head = String::from_utf8_lossy(&raw[..hend.unwrap_or(raw.len())]);
                    let body_bytes = &raw[hend.unwrap_or(raw.len())..];
                    let first = head.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let target = parts.next().unwrap_or("/");
                    let path = target.split('?').next().unwrap_or("/");
                    let is_sse = head
                        .to_ascii_lowercase()
                        .contains("accept: text/event-stream");

                    if path == "/token" {
                        let body = json!({
                            "access_token": "mock_acc",
                            "id_token": "mock_google_id",
                            "expires_in": 3600
                        })
                        .to_string();
                        write_json(&mut sock, "200 OK", &body).await;
                        return;
                    }
                    if path == "/firebase-signin" {
                        let body = json!({
                            "localId": "fb_user_1",
                            "idToken": "fb_tok_1",
                            "refreshToken": "fb_ref_1",
                            "expiresIn": "3600"
                        })
                        .to_string();
                        write_json(&mut sock, "200 OK", &body).await;
                        return;
                    }

                    let key = path.trim_end_matches(".json").to_string();

                    if method == "PATCH" {
                        let patch: Value = serde_json::from_slice(body_bytes).unwrap_or(json!({}));
                        let mut map = db.lock().await;
                        let entry = map.entry(key).or_insert_with(|| json!({}));
                        if let (Some(dst), Some(src)) = (entry.as_object_mut(), patch.as_object()) {
                            for (k, v) in src {
                                dst.insert(k.clone(), v.clone());
                            }
                        }
                        write_json(&mut sock, "200 OK", &entry.to_string()).await;
                    } else if method == "PUT" {
                        let val: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
                        db.lock().await.insert(key.clone(), val.clone());
                        if let Some(txs) = waiters.lock().await.remove(&key) {
                            for tx in txs {
                                let _ = tx.send(val.clone());
                            }
                        }
                        write_json(&mut sock, "200 OK", &val.to_string()).await;
                    } else if method == "DELETE" {
                        let mut map = db.lock().await;
                        map.retain(|k, _| k != &key && !k.starts_with(&format!("{key}/")));
                        write_json(&mut sock, "200 OK", "null").await;
                    } else if is_sse {
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                        let existing = db.lock().await.get(&key).cloned();
                        if let Some(val) = existing {
                            let ev = format!(
                                "event: put\ndata: {}\n\n",
                                json!({ "path": "/", "data": val })
                            );
                            let _ = sock.write_all(ev.as_bytes()).await;
                            return;
                        }
                        let (tx, mut rx) = mpsc::unbounded_channel();
                        waiters.lock().await.entry(key).or_default().push(tx);
                        if let Ok(Some(val)) =
                            tokio::time::timeout(Duration::from_secs(15), rx.recv()).await
                        {
                            let ev = format!(
                                "event: put\ndata: {}\n\n",
                                json!({ "path": "/", "data": val })
                            );
                            let _ = sock.write_all(ev.as_bytes()).await;
                        }
                    } else {
                        let map = db.lock().await;
                        if let Some(val) = map.get(&key) {
                            write_json(&mut sock, "200 OK", &val.to_string()).await;
                        } else {
                            let prefix = format!("{key}/");
                            let mut obj = serde_json::Map::new();
                            for (k, v) in map.iter() {
                                if let Some(rest) = k.strip_prefix(&prefix)
                                    && !rest.contains('/')
                                {
                                    obj.insert(rest.to_string(), v.clone());
                                }
                            }
                            let body = if obj.is_empty() {
                                "null".to_string()
                            } else {
                                Value::Object(obj).to_string()
                            };
                            write_json(&mut sock, "200 OK", &body).await;
                        }
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    async fn write_json(sock: &mut tokio::net::TcpStream, status: &str, body: &str) {
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = sock.write_all(resp.as_bytes()).await;
    }

    #[test]
    fn allowlist_permits_viewer_browser_terminal_and_shell_but_blocks_privileged_host_calls() {
        assert!(is_allowed_remote_method("session.send"));
        assert!(is_allowed_remote_method("settings.save_app"));
        assert!(is_allowed_remote_method("cron.list"));
        assert!(is_allowed_remote_method("mcp.list"));
        assert!(is_allowed_remote_method("remote.ui_sync"));
        assert!(is_allowed_remote_method("remote.host_info"));
        assert!(is_allowed_remote_method("viewer.list_directory"));
        assert!(is_allowed_remote_method("viewer.read_file"));
        assert!(is_allowed_remote_method("viewer.save_file"));
        assert!(is_allowed_remote_method("viewer.git_changes"));
        assert!(is_allowed_remote_method("viewer.agent_changes"));
        assert!(is_allowed_remote_method("browser.navigate"));
        assert!(is_allowed_remote_method("browser.remote_subscribe"));
        assert!(is_allowed_remote_method("browser.remote_input"));
        assert!(is_allowed_remote_method("terminal.spawn"));
        assert!(is_allowed_remote_method("shell.open_external"));
        assert!(is_allowed_remote_method("shell.open_browser"));
        assert!(is_allowed_remote_method("shell.open_in"));
        assert!(!is_allowed_remote_method("window.close"));
        assert!(!is_allowed_remote_method("window.exit"));
        assert!(!is_allowed_remote_method("updater.restart"));
        assert!(!is_allowed_remote_method("shell.open_settings"));
        assert!(!is_allowed_remote_method("shell.pick_directory"));
    }

    #[tokio::test]
    async fn full_p2p_webrtc_remote_control_discovers_multi_host_and_mirrors_state() {
        let rtdb_base = spawn_mock_firebase_rtdb().await;
        let host_dir = TempRoot::new("host");
        let client_dir = TempRoot::new("client");

        let endpoints = GoogleOAuthEndpoints {
            token_url: format!("{rtdb_base}/token"),
            firebase_signin_url: format!("{rtdb_base}/firebase-signin"),
            ..GoogleOAuthEndpoints::default()
        };

        let host_state = BridgeState::init_with_oauth(
            OperonPaths::from_root(&host_dir.0),
            Arc::new(MemoryTokenStore::new(Some("h_ref".into()))),
            Arc::new(DummyBrowser),
            endpoints.clone(),
        )
        .unwrap();
        let client_state = BridgeState::init_with_oauth(
            OperonPaths::from_root(&client_dir.0),
            Arc::new(MemoryTokenStore::new(Some("c_ref".into()))),
            Arc::new(DummyBrowser),
            endpoints,
        )
        .unwrap();

        for st in [&host_state, &client_state] {
            let mut app = st.config.load_app().await.unwrap();
            app.sync.google_client_id = "cid".into();
            app.sync.firebase_database_url = rtdb_base.clone();
            app.sync.remote_enabled = true;
            st.config.save_app(app).await.unwrap();

            let mut prof = st.config.load_profile_raw().await.unwrap();
            prof.google_account = Some(GoogleAccountProfile {
                sub: "sub_1".into(),
                email: "user@operon.dev".into(),
                name: "User".into(),
                avatar_url: String::new(),
            });
            st.config.save_profile(prof).await.unwrap();
        }

        // Seed host UI state (Research + open Settings) to verify initial `remote.ui_snapshot`.
        host_state
            .set_cached_ui_state(RemoteUiState {
                active_mode: SessionMode::Research,
                active_session_id: None,
                workspace_dir: None,
                active_branch_name: None,
                settings_open: true,
                active_settings_tab: Some("appearance".into()),
                overview_open: true,
                right_sidebar_open: false,
                right_sidebar_tab: None,
                right_sidebar_tabs: None,
                right_sidebar_active_tab_id: None,
                review_scope: None,
                review_selected_file: None,
                remote_browser_url: None,
                auto_approve: true,
                selected_model_by_mode: None,
                origin: "host".into(),
                seq: 3,
            })
            .await;

        let host_events: Arc<AsyncMutex<Vec<Value>>> = Arc::new(AsyncMutex::new(Vec::new()));
        let hv = Arc::clone(&host_events);
        let host_router = RpcRouter::new(Arc::clone(&host_state));
        let host_router_for_sink = host_router.clone();
        host_router.set_sink(Arc::new(CallbackSink::new(move |frame: &str| {
            if let Ok(v) = serde_json::from_str::<Value>(frame) {
                if let Ok(mut g) = hv.try_lock() {
                    g.push(v.clone());
                }
                // Simulate parent host shell replying to `host.rpc` reverse requests.
                if v["method"] == "host.rpc"
                    && let Some(id) = v.get("id").cloned()
                {
                    let reply = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "ok": true, "echoed_method": v["params"]["method"] }
                    })
                    .to_string();
                    let r = host_router_for_sink.clone();
                    tokio::spawn(async move {
                        let _ = r.handle_local_json_str(&reply).await;
                    });
                }
            }
            Ok(())
        })));

        // Start Desktop + Chrome sharing the EXACT same ~/.operon/device.local.json!
        let desktop_handle = spawn_remote_host_loop(host_router.clone(), HostKind::Desktop);
        let chrome_handle =
            spawn_remote_host_loop(RpcRouter::new(Arc::clone(&host_state)), HostKind::Chrome);

        let client_events: Arc<AsyncMutex<Vec<Value>>> = Arc::new(AsyncMutex::new(Vec::new()));
        let cv = Arc::clone(&client_events);
        let client_router = RpcRouter::new(Arc::clone(&client_state));
        client_router.set_sink(Arc::new(CallbackSink::new(move |frame: &str| {
            if let Ok(v) = serde_json::from_str::<Value>(frame)
                && let Ok(mut g) = cv.try_lock()
            {
                g.push(v);
            }
            Ok(())
        })));

        // Wait until both Desktop and Chrome register distinct peer_keys in Firebase RTDB.
        let mut desktop_peer_key = None;
        for _ in 0..40 {
            let resp: Value = serde_json::from_str(
                &client_router
                    .handle_json_str(
                        r#"{"jsonrpc":"2.0","id":1,"method":"remote.devices","params":{}}"#,
                    )
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert!(
                resp.get("error").is_none(),
                "remote.devices failed against mock Firebase: {resp}"
            );
            if let Some(arr) = resp["result"]["devices"].as_array()
                && arr.len() == 2
            {
                assert_eq!(
                    arr[0]["device_id"], arr[1]["device_id"],
                    "Desktop and Chrome on same machine must share device_id"
                );
                assert_ne!(
                    arr[0]["peer_key"], arr[1]["peer_key"],
                    "Desktop and Chrome must advertise distinct peer_keys"
                );
                desktop_peer_key = arr
                    .iter()
                    .find(|d| d["host"] == "desktop")
                    .and_then(|d| d["peer_key"].as_str())
                    .map(str::to_string);
                break;
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        let target_pk = desktop_peer_key.expect("expected both Desktop and Chrome registered");

        // Connect through the mock RTDB and verify that the WebRTC channel opens.
        let conn_resp: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "remote.connect",
                        "params": { "device_id": target_pk }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            conn_resp["result"]["connected"], true,
            "connect resp: {conn_resp}"
        );

        // Verify Mobile received initial `remote.ui_snapshot` matching Desktop's state!
        let mut saw_snapshot = false;
        for _ in 0..40 {
            if client_events.lock().await.iter().any(|ev| {
                ev["method"] == "remote.ui_snapshot"
                    && ev["params"]["active_settings_tab"] == "appearance"
            }) {
                saw_snapshot = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(saw_snapshot, "expected initial remote.ui_snapshot");

        // Verify full control: Research & Work sessions + viewer.* + host.rpc + host.event!
        let ws_dir = host_dir.0.join("project");
        fs::create_dir_all(&ws_dir).unwrap();
        fs::write(ws_dir.join("hello.txt"), "remote content").unwrap();
        fs::write(host_dir.0.join("outside.txt"), "secret").unwrap();

        let wrk_create: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 31,
                        "method": "session.create",
                        "params": { "mode": "work", "host": "desktop", "workspace_dir": ws_dir }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let wrk_id = wrk_create["result"]["session"]["id"].as_str().unwrap();

        // viewer.list_directory & viewer.read_file succeed over P2P, while traversal stays blocked!
        let list_res: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 32,
                        "method": "viewer.list_directory",
                        "params": { "session_id": wrk_id, "path": "" }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(list_res["result"]["entries"][0]["path"], "hello.txt");

        let read_res: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 33,
                        "method": "viewer.read_file",
                        "params": { "session_id": wrk_id, "path": "hello.txt" }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(read_res["result"]["text"], "remote content");

        let denied_res: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 34,
                        "method": "viewer.read_file",
                        "params": { "session_id": wrk_id, "path": "../outside.txt" }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(denied_res["error"]["code"], -32001);

        // host.rpc roundtrip for shell.open_external / browser.navigate!
        let ext_res: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 35,
                        "method": "shell.open_external",
                        "params": { "url": "https://example.com" }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(ext_res["result"]["ok"], true);
        assert_eq!(ext_res["result"]["echoed_method"], "shell.open_external");

        // Enforce remote_allow_terminal_and_apps = false.
        let mut app = host_state.config.load_app().await.unwrap();
        app.sync.remote_allow_terminal_and_apps = false;
        host_state.config.save_app(app).await.unwrap();
        let blocked_term: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 36,
                        "method": "terminal.spawn",
                        "params": { "terminal_id": "t1", "cols": 80, "rows": 24 }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(blocked_term["error"]["code"], -32001);

        // host.event fans out terminal.output strictly to Mobile without echoing to host primary sink!
        let host_count_before = host_events.lock().await.len();
        let _ = host_router
            .handle_local_json_str(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "host.event",
                    "params": {
                        "method": "terminal.output",
                        "params": { "terminal_id": "t1", "data_base64": "aGk=" }
                    }
                })
                .to_string(),
            )
            .await;
        let mut saw_term_output = false;
        for _ in 0..40 {
            if client_events.lock().await.iter().any(|ev| {
                ev["method"] == "terminal.output" && ev["params"]["data_base64"] == "aGk="
            }) {
                saw_term_output = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(
            saw_term_output,
            "expected host.event terminal.output on Mobile"
        );
        assert_eq!(
            host_events.lock().await.len(),
            host_count_before,
            "host.event must not echo to primary"
        );

        let res_create: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":3,"method":"session.create","params":{"mode":"research","host":"mobile"}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let res_id = res_create["result"]["session"]["id"].as_str().unwrap();
        assert!(host_state.session_store.load_bundle(res_id).await.is_ok());

        // Verify `remote.ui_sync` from Mobile arrives on Desktop's local primary sink!
        let _ = client_router
            .handle_json_str(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "remote.ui_sync",
                    "params": {
                        "active_mode": "work",
                        "active_session_id": res_id,
                        "settings_open": false,
                        "origin": "client",
                        "seq": 1
                    }
                })
                .to_string(),
            )
            .await
            .unwrap();

        let mut saw_host_sync = false;
        for _ in 0..40 {
            if host_events
                .lock()
                .await
                .iter()
                .any(|ev| ev["method"] == "remote.ui_sync" && ev["params"]["origin"] == "client")
            {
                saw_host_sync = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(
            saw_host_sync,
            "expected remote.ui_sync on host primary sink"
        );

        // Disconnect cleanly.
        let disc: Value = serde_json::from_str(
            &client_router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":5,"method":"remote.disconnect","params":{}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(disc["result"]["connected"], false);

        desktop_handle.shutdown(Duration::from_secs(2)).await;
        chrome_handle.shutdown(Duration::from_secs(2)).await;
    }
}
