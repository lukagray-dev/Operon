//! Anthropic Messages API SSE event parser.

use serde_json::Value;

use crate::context::normalize::NormalizedStreamDelta;
use crate::error::{OperonError, Result};

/// Parses a single Anthropic SSE `event` + `data` pair into [`NormalizedStreamDelta`]s.
pub fn parse_sse_event(event_name: Option<&str>, data: &str) -> Result<Vec<NormalizedStreamDelta>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let payload: Value = serde_json::from_str(trimmed).map_err(|err| OperonError::Provider {
        provider: "anthropic".into(),
        status: None,
        message: format!("malformed Anthropic SSE JSON: {err}"),
    })?;

    let kind = payload
        .get("type")
        .and_then(Value::as_str)
        .or(event_name)
        .unwrap_or("");

    let mut deltas = Vec::new();

    match kind {
        "error" => {
            let msg = payload
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Anthropic streaming error");
            return Err(OperonError::Provider {
                provider: "anthropic".into(),
                status: None,
                message: msg.to_string(),
            });
        }

        "message_start" => {
            if let Some(usage) = payload.get("message").and_then(|m| m.get("usage")) {
                let base_in = usage
                    .get("input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cache_create = usage
                    .get("cache_creation_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cache_read = usage
                    .get("cache_read_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let total_in = base_in
                    .saturating_add(cache_create)
                    .saturating_add(cache_read);
                if total_in > 0 {
                    deltas.push(NormalizedStreamDelta::Usage {
                        input_tokens: Some(total_in),
                        output_tokens: usage.get("output_tokens").and_then(Value::as_u64),
                    });
                }
            }
        }

        "content_block_start" => {
            let index = payload.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            if let Some(cb) = payload.get("content_block")
                && cb.get("type").and_then(Value::as_str) == Some("tool_use")
            {
                let call_id = cb
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let name = cb
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                deltas.push(NormalizedStreamDelta::ToolCallStart {
                    index,
                    call_id,
                    name,
                });
            }
        }

        "content_block_delta" => {
            let index = payload.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            if let Some(delta) = payload.get("delta") {
                match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(Value::as_str)
                            && !text.is_empty()
                        {
                            deltas.push(NormalizedStreamDelta::TextDelta {
                                text: text.to_string(),
                            });
                        }
                    }
                    "thinking_delta" => {
                        if let Some(thinking) = delta.get("thinking").and_then(Value::as_str)
                            && !thinking.is_empty()
                        {
                            deltas.push(NormalizedStreamDelta::ThinkingDelta {
                                text: thinking.to_string(),
                            });
                        }
                    }
                    "signature_delta" => {
                        if let Some(sig) = delta.get("signature").and_then(Value::as_str)
                            && !sig.is_empty()
                        {
                            deltas.push(NormalizedStreamDelta::ReasoningSignature {
                                key: "anthropic_signature".into(),
                                value: sig.to_string(),
                            });
                        }
                    }
                    "input_json_delta" => {
                        if let Some(partial) = delta.get("partial_json").and_then(Value::as_str)
                            && !partial.is_empty()
                        {
                            deltas.push(NormalizedStreamDelta::ToolCallArgsDelta {
                                index,
                                args_delta: partial.to_string(),
                            });
                        }
                    }
                    _ => {}
                }
            }
        }

        "message_delta" => {
            if let Some(output_tokens) = payload
                .get("usage")
                .and_then(|u| u.get("output_tokens"))
                .and_then(Value::as_u64)
            {
                deltas.push(NormalizedStreamDelta::Usage {
                    input_tokens: None,
                    output_tokens: Some(output_tokens),
                });
            }
        }

        "message_stop" => {
            deltas.push(NormalizedStreamDelta::Done);
        }

        _ => {}
    }

    Ok(deltas)
}
