//! Desktop child-process bridge to the headless async `operon` JSON-RPC 2.0 daemon.
//!
//! Spawns `operon --stdio` lazily on first RPC call and multiplexes requests and
//! unsolicited notifications (`storage.changed`, `session.event`) over `stdin`/`stdout`:
//! - Concurrent calls are correlated by JSON-RPC `id` via `oneshot` channels.
//! - Unsolicited notifications without an `id` are emitted immediately to Tauri WebViews
//!   via `AppHandle::emit("operon:rpc", line)`.

use std::collections::HashMap;
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use operon_bridge::protocol::rpc_id_key;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{Mutex as AsyncMutex, oneshot};

/// Maximum time to wait for a single daemon RPC reply before timing out.
const DAEMON_CALL_TIMEOUT: Duration = Duration::from_secs(120);

type PendingMap = Arc<Mutex<HashMap<String, oneshot::Sender<String>>>>;

/// Holds the active `operon` child process pipes and its dedicated stdout reader thread.
pub struct DaemonProcess {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pending: PendingMap,
    alive: Arc<std::sync::atomic::AtomicBool>,
}

impl DaemonProcess {
    /// Spawns `operon --stdio` and starts the background stdout reader thread.
    pub fn spawn(binary_path: &Path, app_handle: Option<AppHandle>) -> Result<Self, String> {
        let mut child = Command::new(binary_path)
            .args(["--stdio", "--host", "desktop"])
            .env("OPERON_ENABLE_INBOUND", "1")
            .env("OPERON_ENABLE_SCHEDULER", "1")
            .env("OPERON_HOST_CAPABILITY_BUILTIN_BROWSER", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| {
                format!(
                    "failed to spawn operon daemon at {}: {err}",
                    binary_path.display()
                )
            })?;

        let stdin = Arc::new(Mutex::new(Some(
            child
                .stdin
                .take()
                .ok_or_else(|| "missing stdin pipe on operon daemon".to_string())?,
        )));
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "missing stdout pipe on operon daemon".to_string())?;

        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));

        let pending_reader = Arc::clone(&pending);
        let alive_reader = Arc::clone(&alive);
        let stdin_reader = Arc::clone(&stdin);

        std::thread::Builder::new()
            .name("operon-daemon-stdout".to_string())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            route_daemon_line(
                                trimmed,
                                &pending_reader,
                                &stdin_reader,
                                app_handle.as_ref(),
                            );
                        }
                        Err(_) => break,
                    }
                }

                alive_reader.store(false, std::sync::atomic::Ordering::SeqCst);
                if let Ok(mut guard) = pending_reader.lock() {
                    guard.clear();
                }
            })
            .map_err(|err| format!("failed to spawn daemon stdout reader thread: {err}"))?;

        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            stdin,
            pending,
            alive,
        })
    }

    fn is_alive(&self) -> bool {
        self.alive.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Writes a compact JSON-RPC line to daemon stdin and awaits its correlated reply if `id` is present.
    pub async fn send_line(&self, payload: &str, id_key: Option<String>) -> Result<String, String> {
        let rx = if let Some(ref key) = id_key {
            let (tx, rx) = oneshot::channel();
            let mut guard = self
                .pending
                .lock()
                .map_err(|_| "pending RPC map lock poisoned".to_string())?;
            guard.insert(key.clone(), tx);
            Some(rx)
        } else {
            None
        };

        let compact = payload.replace(['\r', '\n'], "");
        {
            let mut stdin_guard = self
                .stdin
                .lock()
                .map_err(|_| "daemon stdin lock poisoned".to_string())?;
            let Some(pipe) = stdin_guard.as_mut() else {
                if let Some(ref key) = id_key
                    && let Ok(mut guard) = self.pending.lock()
                {
                    guard.remove(key);
                }
                return Err("operon daemon stdin is already closed".to_string());
            };
            if let Err(err) = pipe
                .write_all(compact.as_bytes())
                .and_then(|()| pipe.write_all(b"\n"))
                .and_then(|()| pipe.flush())
            {
                if let Some(ref key) = id_key
                    && let Ok(mut guard) = self.pending.lock()
                {
                    guard.remove(key);
                }
                return Err(format!("failed writing to operon daemon stdin: {err}"));
            }
        }

        let Some(receiver) = rx else {
            return Ok(String::new());
        };

        match tokio::time::timeout(DAEMON_CALL_TIMEOUT, receiver).await {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(_)) => Err("operon daemon closed stdout before replying".to_string()),
            Err(_) => {
                if let Some(ref key) = id_key
                    && let Ok(mut guard) = self.pending.lock()
                {
                    guard.remove(key);
                }
                Err("operon daemon RPC timed out".to_string())
            }
        }
    }

    /// Closes stdin to trigger graceful daemon shutdown (Firebase `online: false`, P2P `Bye`),
    /// waiting briefly before falling back to `kill()`.
    pub fn shutdown_graceful(&self) {
        if let Ok(mut stdin_guard) = self.stdin.lock() {
            let _ = stdin_guard.take();
        }
        if let Ok(mut child) = self.child.lock() {
            let deadline = std::time::Instant::now() + Duration::from_millis(2000);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => return,
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return;
                    }
                }
            }
        }
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        self.shutdown_graceful();
    }
}

fn write_stdin_line(stdin: &Mutex<Option<ChildStdin>>, line: &str) -> Result<(), String> {
    let compact = line.replace(['\r', '\n'], "");
    let mut guard = stdin
        .lock()
        .map_err(|_| "daemon stdin lock poisoned".to_string())?;
    let Some(pipe) = guard.as_mut() else {
        return Err("operon daemon stdin is already closed".to_string());
    };
    pipe.write_all(compact.as_bytes())
        .and_then(|()| pipe.write_all(b"\n"))
        .and_then(|()| pipe.flush())
        .map_err(|err| format!("failed writing to operon daemon stdin: {err}"))
}

fn route_daemon_line(
    line: &str,
    pending: &PendingMap,
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
    app_handle: Option<&AppHandle>,
) {
    let parsed_line = serde_json::from_str::<Value>(line).ok();

    // Handle daemon-initiated reverse-RPC (`browser.call` -> `rev_<ULID>`) directly against
    // Tauri's built-in browser rather than forwarding it as an unsolicited UI notification.
    if let Some(ref parsed) = parsed_line
        && parsed.get("method").and_then(Value::as_str) == Some("browser.call")
        && let Some(id_val) = parsed.get("id").cloned()
        && let Some(app) = app_handle.cloned()
    {
        let params = parsed.get("params").cloned().unwrap_or(Value::Null);
        let stdin_reply = Arc::clone(stdin);
        tauri::async_runtime::spawn(async move {
            let reply = if let Some(browsers) = app.try_state::<crate::browser::Browsers>() {
                match browsers.handle_agent_call(&app, &params).await {
                    Ok(result) => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "result": result,
                    }),
                    Err((code, message, data)) => {
                        let mut err = serde_json::json!({
                            "code": code,
                            "message": message,
                        });
                        if let Some(d) = data {
                            err["data"] = d;
                        }
                        serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id_val,
                            "error": err,
                        })
                    }
                }
            } else {
                serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "error": {
                        "code": -32000,
                        "message": "Built-in Desktop browser is unavailable.",
                        "data": { "kind": "unavailable" },
                    },
                })
            };
            let _ = write_stdin_line(&stdin_reply, &reply.to_string());
        });
        return;
    }

    if let Some(ref parsed) = parsed_line
        && let Some(id_val) = parsed.get("id")
        && let Some(key) = rpc_id_key(id_val)
    {
        let sender = pending.lock().ok().and_then(|mut map| map.remove(&key));
        if let Some(tx) = sender {
            let _ = tx.send(line.to_string());
            return;
        }
    }

    // Handle daemon-initiated generic reverse-RPC (`host.rpc` -> `rev_<ULID>`) for remote
    // Mobile control of Desktop `browser.*`, `terminal.*`, and `shell.*`.
    if let Some(ref parsed) = parsed_line
        && parsed.get("method").and_then(Value::as_str) == Some("host.rpc")
        && let Some(id_val) = parsed.get("id").cloned()
        && let Some(app) = app_handle.cloned()
    {
        let method_opt = parsed
            .get("params")
            .and_then(|p| p.get("method"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let params = parsed
            .get("params")
            .and_then(|p| p.get("params"))
            .cloned()
            .unwrap_or(Value::Null);
        let stdin_reply = Arc::clone(stdin);
        tauri::async_runtime::spawn(async move {
            let reply = match method_opt {
                Some(method) => match crate::dispatch_remote_host_rpc(&app, &method, &params).await
                {
                    Ok(result) => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "result": result,
                    }),
                    Err((code, message)) => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "error": { "code": code, "message": message },
                    }),
                },
                None => serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "error": { "code": -32602, "message": "Missing host.rpc target method" },
                }),
            };
            let _ = write_stdin_line(&stdin_reply, &reply.to_string());
        });
        return;
    }

    // Unsolicited notifications (`storage.changed`, `session.event`) carry no `id`.
    if let Some(app) = app_handle {
        if let Some(method) = parsed_line
            .as_ref()
            .and_then(|v| v.get("method"))
            .and_then(Value::as_str)
        {
            if method == "storage.changed" {
                if let Some(state) =
                    app.try_state::<crate::desktop_behavior::DesktopBehaviorState>()
                {
                    state.reload_from_disk(app);
                }
                if let Some(browsers) = app.try_state::<crate::browser::Browsers>() {
                    browsers.reload_config();
                }
            } else if method == "remote.host_connection_changed"
                && let Some(controlled) = parsed_line
                    .as_ref()
                    .and_then(|v| v.get("params"))
                    .and_then(|p| p.get("controlled"))
                    .and_then(Value::as_bool)
                && let Some(bridge) = app.try_state::<DaemonBridge>()
            {
                bridge.set_remote_controlled(controlled);
            }
        }
        let _ = app.emit("operon:rpc", line.to_string());
    }
}

/// Managed Tauri state wrapping the lazily-started [`DaemonProcess`].
#[derive(Default)]
pub struct DaemonBridge {
    process: AsyncMutex<Option<Arc<DaemonProcess>>>,
    app_handle: OnceLock<AppHandle>,
    remote_controlled: AtomicBool,
}

impl DaemonBridge {
    /// Creates an unstarted `DaemonBridge` (daemon spawns on first RPC call).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates whether a remote Mobile peer is actively controlling this Desktop host.
    pub fn set_remote_controlled(&self, controlled: bool) {
        self.remote_controlled.store(controlled, Ordering::SeqCst);
    }

    /// Returns `true` while a remote Mobile peer is actively controlling this Desktop host.
    #[must_use]
    pub fn is_remote_controlled(&self) -> bool {
        self.remote_controlled.load(Ordering::SeqCst)
    }

    /// Forwards a host-shell notification (`terminal.output`, `terminal.exit`,
    /// `browser.agent_open_tab`, etc.) to `operon` daemon strictly when a remote peer is active.
    pub fn emit_host_event(&self, method: &str, params: Value) {
        if !self.is_remote_controlled() {
            return;
        }
        let Ok(guard) = self.process.try_lock() else {
            return;
        };
        let Some(proc_arc) = guard.as_ref() else {
            return;
        };
        let notif = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "host.event",
            "params": {
                "method": method,
                "params": params,
            },
        })
        .to_string();
        let _ = write_stdin_line(&proc_arc.stdin, &notif);
    }

    /// Registers the Tauri [`AppHandle`] so unsolicited notifications forward to WebViews.
    pub fn set_app_handle(&self, app: AppHandle) {
        let _ = self.app_handle.set(app);
    }

    /// Locates the `operon` binary next to the current executable or on `PATH`.
    #[must_use]
    pub fn locate_binary() -> PathBuf {
        let bin_name = if cfg!(windows) {
            "operon.exe"
        } else {
            "operon"
        };

        if let Ok(exe) = env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let sibling = dir.join(bin_name);
            if sibling.is_file() {
                return sibling;
            }
        }

        PathBuf::from(bin_name)
    }

    async fn get_or_spawn(&self) -> Result<Arc<DaemonProcess>, String> {
        let mut guard = self.process.lock().await;
        if let Some(proc_arc) = guard.as_ref()
            && proc_arc.is_alive()
        {
            return Ok(Arc::clone(proc_arc));
        }

        let bin = Self::locate_binary();
        let app_handle = self.app_handle.get().cloned();
        let spawned = Arc::new(DaemonProcess::spawn(&bin, app_handle)?);
        *guard = Some(Arc::clone(&spawned));
        Ok(spawned)
    }

    /// Gracefully stops the running `operon` child process on Desktop app exit.
    pub fn shutdown_graceful(&self) {
        if let Ok(mut guard) = self.process.try_lock()
            && let Some(proc_arc) = guard.take()
        {
            proc_arc.shutdown_graceful();
        }
    }

    /// Sends a raw JSON-RPC 2.0 request to the daemon, correlating the reply by `id`.
    pub async fn call(&self, payload: &str) -> Result<String, String> {
        let id_key = serde_json::from_str::<Value>(payload)
            .ok()
            .and_then(|v| v.get("id").and_then(rpc_id_key));

        let proc_arc = self.get_or_spawn().await?;
        match proc_arc.send_line(payload, id_key.clone()).await {
            Ok(reply) => Ok(reply),
            Err(first_err) => {
                // If the daemon exited, drop it and retry once cleanly.
                {
                    let mut guard = self.process.lock().await;
                    *guard = None;
                }
                let restarted = self
                    .get_or_spawn()
                    .await
                    .map_err(|spawn_err| format!("{first_err}; restart failed: {spawn_err}"))?;
                restarted.send_line(payload, id_key).await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_binary_returns_platform_executable_name() {
        let bin = DaemonBridge::locate_binary();
        let name = bin.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if cfg!(windows) {
            assert_eq!(name, "operon.exe");
        } else {
            assert_eq!(name, "operon");
        }
    }

    #[tokio::test]
    async fn daemon_process_handles_concurrent_id_correlated_roundtrip_when_built() {
        let bin_name = if cfg!(windows) {
            "operon.exe"
        } else {
            "operon"
        };
        let candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("target")
            .join("debug")
            .join(bin_name);
        if !candidate.is_file() {
            return;
        }

        let proc_arc = Arc::new(DaemonProcess::spawn(&candidate, None).expect("spawn daemon"));
        let p1 = Arc::clone(&proc_arc);
        let p2 = Arc::clone(&proc_arc);

        let (r1, r2) = tokio::join!(
            p1.send_line(
                r#"{"jsonrpc":"2.0","id":10,"method":"system.ping","params":{}}"#,
                Some("n:10".to_string())
            ),
            p2.send_line(
                r#"{"jsonrpc":"2.0","id":20,"method":"test.unknown","params":{}}"#,
                Some("n:20".to_string())
            ),
        );

        let v1: Value = serde_json::from_str(&r1.expect("reply 1")).expect("json 1");
        let v2: Value = serde_json::from_str(&r2.expect("reply 2")).expect("json 2");
        assert_eq!(v1["id"], 10);
        assert_eq!(v1["result"]["ok"], true);
        assert_eq!(v2["id"], 20);
        assert_eq!(v2["error"]["code"], -32601);
    }
}
