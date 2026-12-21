//! Shared streaming HTTP/SSE transport client calling configured LLM provider endpoints.
//!
//! What this file does:
//! - Executes normalized [`ProviderChatRequest`]s using `reqwest::Client` + `bytes_stream()`.
//! - Sends `Accept-Encoding: identity` so upstream proxies do not wrap SSE streams in
//!   compressed frames that fail with `error decoding response body` on chunk boundaries.
//! - Incrementally parses SSE `event:` and `data:` frames across chunk boundaries and
//!   completes cleanly as soon as `[DONE]` / `message_stop` is buffered.
//! - Retries pre-output transport/decode errors (falling back to HTTP/1.1) and uses an
//!   idle chunk timeout instead of a short total-request timeout.
//! - Supports cooperative mid-stream cancellation via `tokio::select!` on `cmd_rx`.
//! - Sanitizes HTTP error bodies so API keys are never exposed in logs or UI errors.

use std::error::Error as StdError;
use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::mpsc;

use crate::context::normalize::{NormalizedStreamDelta, ProviderChatRequest, parse_sse_frame};
use crate::error::{OperonError, Result};
use crate::events::SessionCommand;
use crate::providers::{Provider, ProviderHttpClient};

/// Idle ceiling waiting for the next SSE chunk from an upstream LLM provider.
const STREAM_CHUNK_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// Maximum retry count when a streaming request fails *before* emitting any delta.
const MAX_PRE_OUTPUT_RETRIES: usize = 2;

/// Outcome of streaming an SSE chat response from an upstream provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamOutcome {
    /// Stream finished naturally (EOF or explicit `[DONE]` / `message_stop`).
    Completed,
    /// User sent `SessionCommand::Cancel` mid-stream.
    Cancelled,
}

/// Streams a [`ProviderChatRequest`] using [`ProviderHttpClient`]'s dedicated SSE clients,
/// automatically retrying transient pre-output transport/decode failures (falling back to
/// HTTP/1.1 to bypass HTTP/2 `RST_STREAM` / frame-decode resets).
pub async fn stream_chat_request_with_http<F>(
    http: &ProviderHttpClient,
    provider: Provider,
    request: &ProviderChatRequest,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    mut on_delta: F,
) -> Result<StreamOutcome>
where
    F: FnMut(NormalizedStreamDelta) -> Result<()>,
{
    let mut use_http1_fallback = false;

    for attempt in 0..=MAX_PRE_OUTPUT_RETRIES {
        let client = if use_http1_fallback {
            http.streaming_http1_client()
        } else {
            http.streaming_client()
        };

        let mut emitted_any_delta = false;
        let res = stream_chat_request(client, provider, request, cmd_rx, |delta| {
            emitted_any_delta = true;
            on_delta(delta)
        })
        .await;

        match res {
            Ok(outcome) => return Ok(outcome),
            Err(err) => {
                let can_retry = !emitted_any_delta
                    && attempt < MAX_PRE_OUTPUT_RETRIES
                    && is_retryable_stream_error(&err);
                if !can_retry {
                    return Err(err);
                }

                // Switch subsequent attempts to HTTP/1.1 in case HTTP/2 framing/RST_STREAM
                // caused an `error decoding response body` or unexpected EOF.
                use_http1_fallback = true;
                tracing::warn!(
                    provider = provider.id(),
                    attempt = attempt + 1,
                    error = %err,
                    "pre-output SSE stream failed; retrying over HTTP/1.1"
                );

                let delay = Duration::from_millis(400 * (attempt as u64 + 1));
                tokio::select! {
                    biased;
                    maybe_cmd = cmd_rx.recv() => {
                        if matches!(maybe_cmd, Some(SessionCommand::Cancel) | None) {
                            return Ok(StreamOutcome::Cancelled);
                        }
                    }
                    () = tokio::time::sleep(delay) => {}
                }
            }
        }
    }

    unreachable!("retry loop always returns on final attempt")
}

/// Streams a [`ProviderChatRequest`] over HTTP/SSE on a single `reqwest::Client`,
/// invoking `on_delta` for each [`NormalizedStreamDelta`] decoded from the upstream stream.
pub async fn stream_chat_request<F>(
    client: &reqwest::Client,
    provider: Provider,
    request: &ProviderChatRequest,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    mut on_delta: F,
) -> Result<StreamOutcome>
where
    F: FnMut(NormalizedStreamDelta) -> Result<()>,
{
    let mut builder = client.post(&request.url);
    let mut has_accept_encoding = false;
    for (k, v) in &request.headers {
        if k.eq_ignore_ascii_case("accept-encoding") {
            has_accept_encoding = true;
        }
        builder = builder.header(k.as_str(), v.as_str());
    }
    if !has_accept_encoding {
        // Prevent CDN/proxy gzip/brotli compression on SSE streams; compressed SSE chunks
        // frequently fail with `error decoding response body` on flush boundaries or resets.
        builder = builder.header("Accept-Encoding", "identity");
    }
    builder = builder.json(&request.body);

    // A provider can queue the request or load a cold model before sending headers.
    let response = tokio::select! {
        biased;
        maybe_cmd = cmd_rx.recv() => {
            if matches!(maybe_cmd, Some(SessionCommand::Cancel) | None) {
                return Ok(StreamOutcome::Cancelled);
            }
            return Ok(StreamOutcome::Cancelled);
        }
        res = builder.send() => match res {
            Ok(resp) => resp,
            Err(err) => {
                return Err(OperonError::Provider {
                    provider: provider.id().to_string(),
                    status: err.status().map(|s| s.as_u16()),
                    message: format!("HTTP request failed: {}", format_reqwest_error_chain(&err)),
                });
            }
        },
    };

    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(OperonError::Provider {
            provider: provider.id().to_string(),
            status: Some(status.as_u16()),
            message: sanitize_upstream_error(&body),
        });
    }

    let mut byte_stream = response.bytes_stream();
    let mut line_buf = String::new();
    let mut current_event: Option<String> = None;
    let mut data_lines: Vec<String> = Vec::new();
    let mut pending_bytes: Vec<u8> = Vec::new();
    let mut saw_done_marker = false;

    loop {
        let next_chunk = tokio::select! {
            biased;
            maybe_cmd = cmd_rx.recv() => {
                if matches!(maybe_cmd, Some(SessionCommand::Cancel) | None) {
                    return Ok(StreamOutcome::Cancelled);
                }
                continue;
            }
            timed = tokio::time::timeout(STREAM_CHUNK_IDLE_TIMEOUT, byte_stream.next()) => {
                match timed {
                    Ok(chunk_opt) => chunk_opt,
                    Err(_) => {
                        if saw_done_marker {
                            break;
                        }
                        return Err(OperonError::Provider {
                            provider: provider.id().to_string(),
                            status: None,
                            message: format!(
                                "SSE stream stalled (no chunk received within {}s)",
                                STREAM_CHUNK_IDLE_TIMEOUT.as_secs()
                            ),
                        });
                    }
                }
            }
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };
        let bytes = match chunk_res {
            Ok(b) => b,
            Err(err) => {
                // If `[DONE]` was already buffered (e.g., server sent `data: [DONE]` and closed
                // abruptly without a trailing blank line or closing chunk), finish cleanly.
                if saw_done_marker {
                    break;
                }
                return Err(OperonError::Provider {
                    provider: provider.id().to_string(),
                    status: err.status().map(|s| s.as_u16()),
                    message: format!("HTTP request failed: {}", format_reqwest_error_chain(&err)),
                });
            }
        };
        pending_bytes.extend_from_slice(&bytes);

        // Decode valid UTF-8 prefix cleanly even if a multi-byte char spans TCP chunks.
        let valid_up_to = match std::str::from_utf8(&pending_bytes) {
            Ok(_) => pending_bytes.len(),
            Err(err) => err.valid_up_to(),
        };
        if valid_up_to > 0 {
            let chunk_str =
                std::str::from_utf8(&pending_bytes[..valid_up_to]).expect("validated UTF-8 prefix");
            line_buf.push_str(chunk_str);
            pending_bytes.drain(..valid_up_to);
        }

        while let Some(nl_pos) = line_buf.find('\n') {
            let raw_line = line_buf[..nl_pos].trim_end_matches('\r').to_string();
            line_buf.drain(..=nl_pos);

            if raw_line.is_empty() {
                if flush_sse_event(
                    provider,
                    current_event.take().as_deref(),
                    &mut data_lines,
                    &mut on_delta,
                )? {
                    return Ok(StreamOutcome::Completed);
                }
                continue;
            }

            if raw_line.starts_with(':') {
                // SSE keep-alive comment.
                continue;
            }

            if let Some(ev) = raw_line.strip_prefix("event:") {
                current_event = Some(ev.trim().to_string());
            } else if let Some(data) = raw_line.strip_prefix("data:") {
                let trimmed_data = data.trim_start();
                if trimmed_data.trim() == "[DONE]" {
                    saw_done_marker = true;
                    data_lines.push("[DONE]".to_string());
                    if flush_sse_event(
                        provider,
                        current_event.take().as_deref(),
                        &mut data_lines,
                        &mut on_delta,
                    )? {
                        return Ok(StreamOutcome::Completed);
                    }
                    continue;
                }
                data_lines.push(trimmed_data.to_string());
            }
        }

        // Handle `data: [DONE]` sent in a final chunk without a trailing newline yet.
        if line_buf
            .trim()
            .strip_prefix("data:")
            .is_some_and(|rest| rest.trim() == "[DONE]")
        {
            saw_done_marker = true;
        }
    }

    // Flush any trailing line / buffered SSE frame at EOF.
    let trailing = line_buf.trim_end_matches('\r');
    if let Some(data) = trailing.strip_prefix("data:") {
        data_lines.push(data.trim_start().to_string());
    }
    if !data_lines.is_empty() {
        let _ = flush_sse_event(
            provider,
            current_event.as_deref(),
            &mut data_lines,
            &mut on_delta,
        )?;
    }

    Ok(StreamOutcome::Completed)
}

fn is_retryable_stream_error(err: &OperonError) -> bool {
    match err {
        OperonError::Http(_) => true,
        OperonError::Provider {
            status, message, ..
        } => match status {
            None => message.contains("HTTP request failed") || message.contains("stalled"),
            Some(code) => *code == 408 || *code == 429 || *code >= 500,
        },
        _ => false,
    }
}

/// Formats a `reqwest::Error` together with its full `Error::source()` chain so stream decode,
/// HTTP/2, TLS, or socket causes are visible instead of opaque `"error decoding response body"`.
#[must_use]
pub fn format_reqwest_error_chain(err: &reqwest::Error) -> String {
    let mut parts = vec![err.to_string()];
    let mut source: Option<&dyn StdError> = err.source();
    while let Some(src) = source {
        let msg = src.to_string();
        if !msg.is_empty() && parts.last().is_none_or(|prev| prev != &msg) {
            parts.push(msg);
        }
        source = src.source();
    }
    parts.join(": ")
}

fn flush_sse_event<F>(
    provider: Provider,
    event_name: Option<&str>,
    data_lines: &mut Vec<String>,
    on_delta: &mut F,
) -> Result<bool>
where
    F: FnMut(NormalizedStreamDelta) -> Result<()>,
{
    if data_lines.is_empty() {
        return Ok(false);
    }
    let joined = data_lines.join("\n");
    data_lines.clear();

    let deltas = parse_sse_frame(provider, event_name, &joined)?;
    let mut done = false;
    for delta in deltas {
        if matches!(delta, NormalizedStreamDelta::Done) {
            done = true;
        }
        on_delta(delta)?;
    }
    Ok(done)
}

fn sanitize_upstream_error(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "upstream returned an empty error response".to_string();
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(msg) = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(serde_json::Value::as_str)
    {
        return msg.chars().take(300).collect();
    }
    trimmed.chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test(start_paused = true)]
    async fn slow_provider_can_send_response_headers_after_ninety_seconds() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock provider");
        let request = ProviderChatRequest {
            url: format!(
                "http://{}/v1/chat/completions",
                listener.local_addr().unwrap()
            ),
            headers: Vec::new(),
            body: serde_json::json!({"model": "test", "stream": true}),
        };
        let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
        let http = ProviderHttpClient::new();
        let mut reply = String::new();
        let stream = stream_chat_request_with_http(
            &http,
            Provider::Nvidia,
            &request,
            &mut cmd_rx,
            |delta| {
                if let NormalizedStreamDelta::TextDelta { text } = delta {
                    reply.push_str(&text);
                }
                Ok(())
            },
        );
        let serve = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 4096];
            assert!(socket.read(&mut buf).await.unwrap() > 0);
            tokio::time::sleep(Duration::from_secs(120)).await;
            socket
                .write_all(concat!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Ready\"}}]}\n\n",
                    "data: [DONE]\n\n",
                ).as_bytes())
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(stream, serve);
        assert_eq!(result.unwrap(), StreamOutcome::Completed);
        assert_eq!(reply, "Ready");
    }

    #[tokio::test]
    async fn done_without_trailing_blank_line_and_pre_output_retry_both_succeed() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock sse");
        let addr = listener.local_addr().unwrap();
        let attempt = Arc::new(AtomicUsize::new(0));
        let seen_identity = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let attempt_bg = Arc::clone(&attempt);
        let seen_identity_bg = Arc::clone(&seen_identity);

        std::thread::spawn(move || {
            for stream_res in listener.incoming().take(2) {
                let Ok(mut sock) = stream_res else { break };
                let mut req_buf = [0_u8; 4096];
                let n = sock.read(&mut req_buf).unwrap_or(0);
                let req_str = String::from_utf8_lossy(&req_buf[..n]).to_ascii_lowercase();
                if req_str.contains("accept-encoding: identity") {
                    seen_identity_bg.store(true, Ordering::SeqCst);
                }

                let idx = attempt_bg.fetch_add(1, Ordering::SeqCst);
                if idx == 0 {
                    // Simulate upstream failing with truncated chunked encoding before any delta.
                    let _ = sock.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nbad",
                    );
                    let _ = sock.flush();
                    drop(sock);
                } else {
                    // Second attempt streams valid delta and `data: [DONE]` WITHOUT trailing `\n\n`,
                    // then drops socket immediately with an incomplete chunk trailer.
                    let payload = concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Recovered\"}}]}\n\n",
                        "data: [DONE]\n",
                    );
                    let chunk_hex = format!("{:x}\r\n{payload}", payload.len());
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{chunk_hex}"
                    );
                    let _ = sock.write_all(resp.as_bytes());
                    let _ = sock.flush();
                    drop(sock);
                }
            }
        });

        let http = ProviderHttpClient::new();
        let req = ProviderChatRequest {
            url: format!("http://{addr}/v1/chat/completions"),
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: serde_json::json!({"model": "test", "stream": true}),
        };
        let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);
        let mut collected = String::new();
        let outcome = stream_chat_request_with_http(&http, Provider::Nvidia, &req, &mut cmd_rx, |delta| {
            if let NormalizedStreamDelta::TextDelta { text } = delta {
                collected.push_str(&text);
            }
            Ok(())
        })
        .await
        .expect("retry after pre-output decode error + [DONE] without trailing blank line should succeed");

        assert_eq!(outcome, StreamOutcome::Completed);
        assert_eq!(collected, "Recovered");
        assert_eq!(attempt.load(Ordering::SeqCst), 2);
        assert!(seen_identity.load(Ordering::SeqCst));
    }
}
