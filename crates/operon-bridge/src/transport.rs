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

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::Serialize;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::Mutex;

/// Maximum Chrome Native Messaging payload size (1 MiB per Chromium host spec).
pub const MAX_NATIVE_MSG_BYTES: usize = 1024 * 1024;

/// Boxed future returned by [`RpcSink::send_frame`].
pub type SinkFuture<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

/// Thread-safe, connection-scoped JSON-RPC 2.0 frame writer.
pub trait RpcSink: Send + Sync {
    /// Writes a single compact JSON-RPC 2.0 frame to the host transport.
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a>;
}

/// Serializes `value` as compact JSON and sends it via `sink`.
pub async fn send_json<T: Serialize + Sync>(
    sink: &dyn RpcSink,
    value: &T,
) -> Result<(), String> {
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
