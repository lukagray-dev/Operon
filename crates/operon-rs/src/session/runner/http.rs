//! Shared streaming HTTP/SSE transport client calling configured LLM provider endpoints.
//!
//! What this file does:
//! - Executes normalized [`ProviderChatRequest`]s using `reqwest::Client` + `bytes_stream()`.
//! - Incrementally parses SSE `event:` and `data:` frames across chunk boundaries.
//! - Supports cooperative mid-stream cancellation via `tokio::select!` on `cmd_rx`.
//! - Sanitizes HTTP error bodies so API keys are never exposed in logs or UI errors.

use futures_util::StreamExt;
use tokio::sync::mpsc;

use crate::context::normalize::{NormalizedStreamDelta, ProviderChatRequest, parse_sse_frame};
use crate::error::{OperonError, Result};
use crate::events::SessionCommand;
use crate::providers::Provider;

/// Outcome of streaming an SSE chat response from an upstream provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamOutcome {
    /// Stream finished naturally (EOF or explicit `[DONE]` / `message_stop`).
    Completed,
    /// User sent `SessionCommand::Cancel` mid-stream.
    Cancelled,
}

/// Streams a [`ProviderChatRequest`] over HTTP/SSE, invoking `on_delta` for each
/// [`NormalizedStreamDelta`] decoded from the upstream stream.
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
    for (k, v) in &request.headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    builder = builder.json(&request.body);

    let response = tokio::select! {
        biased;
        maybe_cmd = cmd_rx.recv() => {
            if matches!(maybe_cmd, Some(SessionCommand::Cancel) | None) {
                return Ok(StreamOutcome::Cancelled);
            }
            return Ok(StreamOutcome::Cancelled);
        }
        res = builder.send() => res?,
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

    loop {
        let next_chunk = tokio::select! {
            biased;
            maybe_cmd = cmd_rx.recv() => {
                if matches!(maybe_cmd, Some(SessionCommand::Cancel) | None) {
                    return Ok(StreamOutcome::Cancelled);
                }
                continue;
            }
            chunk = byte_stream.next() => chunk,
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };
        let bytes = chunk_res?;
        pending_bytes.extend_from_slice(&bytes);

        // Decode valid UTF-8 prefix cleanly even if a multi-byte char spans TCP chunks.
        let valid_up_to = match std::str::from_utf8(&pending_bytes) {
            Ok(_) => pending_bytes.len(),
            Err(err) => err.valid_up_to(),
        };
        if valid_up_to > 0 {
            let chunk_str = std::str::from_utf8(&pending_bytes[..valid_up_to])
                .expect("validated UTF-8 prefix");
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
                data_lines.push(data.trim_start().to_string());
            }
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
