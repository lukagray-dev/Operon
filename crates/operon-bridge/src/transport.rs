//! Async `RpcSink` transport abstraction across all 4 host surfaces.
//!
//! What this file does:
//! - Defines the object-safe `RpcSink` trait for sending JSON-RPC responses, notifications,
//!   and reverse-RPC requests through a single thread-safe writer per connection.
//! - Provides concrete sinks:
//!   - `LineSink`: newline-delimited JSON-RPC over any async `AsyncWrite` (e.g. `tokio::io::Stdout`).
//!   - `NativeMessagingSink`: 4-byte LE length-prefixed JSON-RPC (enforcing Chromium's 1 MiB limit).
//!   - `CallbackSink`: closure/event-emitter sink for Tauri Mobile `app.emit("operon:rpc", ...)` and tests.
//!
//! How it connects:
//! - Consumed by `host::event_pump` (to push streaming `SessionEvent`s and `storage.changed`)
//!   and `bin/operon.rs` / `apps/tauri`.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock as StdRwLock};

use serde::Serialize;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{Mutex, RwLock};

/// Maximum Chrome Native Messaging payload size (1 MiB per Chromium host spec).
pub const MAX_NATIVE_MSG_BYTES: usize = 1024 * 1024;

/// Boxed future returned by [`RpcSink::send_frame`].
pub type SinkFuture<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

/// Thread-safe, connection-scoped JSON-RPC 2.0 frame writer.
pub trait RpcSink: Send + Sync {
    /// Writes a single compact JSON-RPC 2.0 frame to the host transport.
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a>;

    /// Sends a coalesced latest-frame-wins preview update keyed by `key`.
    /// Defaults to [`RpcSink::send_frame`] for transports without coalescing.
    fn send_latest_frame<'a>(&'a self, _key: &'a str, json: &'a str) -> SinkFuture<'a> {
        self.send_frame(json)
    }
}

/// Serializes `value` as compact JSON and sends it via `sink`.
pub async fn send_json<T: Serialize + Sync>(sink: &dyn RpcSink, value: &T) -> Result<(), String> {
    let json = serde_json::to_string(value)
        .map_err(|err| format!("failed to serialize JSON-RPC frame: {err}"))?;
    sink.send_frame(&json).await
}

/// Newline-delimited JSON-RPC 2.0 sink (`--stdio` for Desktop & VS Code).
pub struct LineSink<W> {
    writer: Arc<Mutex<W>>,
}

impl<W> LineSink<W> {
    /// Wraps an async writer (`tokio::io::Stdout`, duplex stream, `Vec<u8>`, etc.).
    #[must_use]
    pub fn new(writer: W) -> Self {
        Self {
            writer: Arc::new(Mutex::new(writer)),
        }
    }
}

impl<W> Clone for LineSink<W> {
    fn clone(&self) -> Self {
        Self {
            writer: Arc::clone(&self.writer),
        }
    }
}

impl<W: AsyncWrite + Unpin + Send + 'static> RpcSink for LineSink<W> {
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a> {
        Box::pin(async move {
            let compact = json.replace(['\r', '\n'], "");
            let mut guard = self.writer.lock().await;
            guard
                .write_all(compact.as_bytes())
                .await
                .map_err(|e| format!("failed writing stdio frame: {e}"))?;
            guard
                .write_all(b"\n")
                .await
                .map_err(|e| format!("failed writing stdio newline: {e}"))?;
            guard
                .flush()
                .await
                .map_err(|e| format!("failed flushing stdio frame: {e}"))?;
            Ok(())
        })
    }
}

/// Chrome / Edge Native Messaging sink (4-byte LE length prefix + UTF-8 JSON).
pub struct NativeMessagingSink<W> {
    writer: Arc<Mutex<W>>,
}

impl<W> NativeMessagingSink<W> {
    /// Wraps an async writer with 4-byte LE framing and Chromium's 1 MiB ceiling.
    #[must_use]
    pub fn new(writer: W) -> Self {
        Self {
            writer: Arc::new(Mutex::new(writer)),
        }
    }
}

impl<W> Clone for NativeMessagingSink<W> {
    fn clone(&self) -> Self {
        Self {
            writer: Arc::clone(&self.writer),
        }
    }
}

impl<W: AsyncWrite + Unpin + Send + 'static> RpcSink for NativeMessagingSink<W> {
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a> {
        Box::pin(async move {
            let bytes = json.as_bytes();
            if bytes.is_empty() || bytes.len() > MAX_NATIVE_MSG_BYTES {
                return Err(format!(
                    "native messaging payload size {} exceeds allowed 1..={MAX_NATIVE_MSG_BYTES} bytes",
                    bytes.len()
                ));
            }
            let len = u32::try_from(bytes.len())
                .map_err(|_| "native messaging frame exceeds u32".to_string())?;

            let mut guard = self.writer.lock().await;
            guard
                .write_all(&len.to_le_bytes())
                .await
                .map_err(|e| format!("failed writing native length header: {e}"))?;
            guard
                .write_all(bytes)
                .await
                .map_err(|e| format!("failed writing native payload: {e}"))?;
            guard
                .flush()
                .await
                .map_err(|e| format!("failed flushing native payload: {e}"))?;
            Ok(())
        })
    }
}

/// Callback-backed sink for Tauri Mobile (`app_handle.emit("operon:rpc", ...)`) and tests.
pub struct CallbackSink<F> {
    callback: F,
}

impl<F> CallbackSink<F> {
    /// Creates a new sink invoking `callback(frame_str)` for each outbound JSON-RPC frame.
    #[must_use]
    pub fn new(callback: F) -> Self {
        Self { callback }
    }
}

impl<F> RpcSink for CallbackSink<F>
where
    F: Fn(&str) -> Result<(), String> + Send + Sync,
{
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a> {
        Box::pin(async move { (self.callback)(json) })
    }
}

/// Fan-out [`RpcSink`] combining the primary host transport (`LineSink`, `NativeMessagingSink`,
/// or `CallbackSink`) with zero or more attached remote-control notification sinks.
///
/// Why this exists:
/// - Attaching a Mobile Remote Cockpit session to Desktop must stream `session.event` and
///   `storage.changed` notifications to Mobile WITHOUT overwriting Desktop's local `LineSink`.
/// - Secondary sinks only receive JSON-RPC notifications (never host-local `rev_*` reverse-RPC
///   browser calls).
#[derive(Default)]
pub struct BroadcastSink {
    primary: StdRwLock<Option<Arc<dyn RpcSink>>>,
    remotes: RwLock<HashMap<String, Arc<dyn RpcSink>>>,
}

impl BroadcastSink {
    /// Creates an empty [`BroadcastSink`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets or replaces the primary host transport sink.
    pub fn set_primary(&self, sink: Arc<dyn RpcSink>) {
        if let Ok(mut guard) = self.primary.write() {
            *guard = Some(sink);
        }
    }

    /// Returns a cloned handle to the primary sink, if set.
    #[must_use]
    pub fn primary(&self) -> Option<Arc<dyn RpcSink>> {
        self.primary.read().ok().and_then(|g| g.clone())
    }

    /// Registers or replaces a named secondary sink (e.g. `"remote_host"`).
    pub async fn set_remote_sink(&self, key: impl Into<String>, sink: Arc<dyn RpcSink>) {
        self.remotes.write().await.insert(key.into(), sink);
    }

    /// Removes a secondary sink when its connection closes.
    pub async fn remove_remote_sink(&self, key: &str) {
        self.remotes.write().await.remove(key);
    }

    /// Sends a JSON-RPC notification strictly to attached remote sinks (never echoing
    /// back into the local host's primary sink).
    pub async fn send_to_remotes_only(&self, json: &str) {
        let targets: Vec<(String, Arc<dyn RpcSink>)> = {
            let guard = self.remotes.read().await;
            guard
                .iter()
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect()
        };
        for (key, sink) in targets {
            if sink.send_frame(json).await.is_err() {
                self.remotes.write().await.remove(&key);
            }
        }
    }

    /// Sends a coalesced latest-frame-wins preview notification strictly to remote sinks.
    pub async fn send_latest_to_remotes_only(&self, frame_key: &str, json: &str) {
        let targets: Vec<(String, Arc<dyn RpcSink>)> = {
            let guard = self.remotes.read().await;
            guard
                .iter()
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect()
        };
        for (key, sink) in targets {
            if sink.send_latest_frame(frame_key, json).await.is_err() {
                self.remotes.write().await.remove(&key);
            }
        }
    }

    /// Returns `true` when either a primary sink or at least one remote sink is registered.
    #[must_use]
    pub fn has_any_sink(&self) -> bool {
        if self.primary().is_some() {
            return true;
        }
        self.remotes
            .try_read()
            .map(|guard| !guard.is_empty())
            .unwrap_or(false)
    }
}

impl RpcSink for BroadcastSink {
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a> {
        Box::pin(async move {
            let primary = self.primary();
            let mut primary_err = None;
            if let Some(sink) = primary
                && let Err(err) = sink.send_frame(json).await
            {
                primary_err = Some(err);
            }

            // Forward only unsolicited notifications (`method` present, no `id`) to remote sinks.
            let is_notification = serde_json::from_str::<serde_json::Value>(json)
                .ok()
                .is_some_and(|v| {
                    v.get("method").and_then(|m| m.as_str()).is_some()
                        && v.get("id").is_none_or(serde_json::Value::is_null)
                });

            if is_notification {
                let targets: Vec<(String, Arc<dyn RpcSink>)> = {
                    let guard = self.remotes.read().await;
                    guard
                        .iter()
                        .map(|(k, v)| (k.clone(), Arc::clone(v)))
                        .collect()
                };
                for (key, sink) in targets {
                    if sink.send_frame(json).await.is_err() {
                        self.remotes.write().await.remove(&key);
                    }
                }
            }

            match primary_err {
                Some(err) => Err(err),
                None => Ok(()),
            }
        })
    }
}
