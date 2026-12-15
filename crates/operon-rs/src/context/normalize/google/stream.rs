//! Google Gemini `:streamGenerateContent?alt=sse` SSE parser.

use serde_json::Value;

use crate::context::normalize::NormalizedStreamDelta;
use crate::error::{OperonError, Result};

/// Parses a single `data:` line from Gemini's SSE `streamGenerateContent` stream.
pub fn parse_sse_data(data: &str) -> Result<Vec<NormalizedStreamDelta>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let payload: Value = serde_json::from_str(trimmed).map_err(|err| OperonError::Provider {
        provider: "gemini".into(),
        status: None,
        message: format!("malformed Gemini SSE JSON: {err}"),
    })?;

    if let Some(err_obj) = payload.get("error") {
        let msg = err_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Gemini streaming error");
        return Err(OperonError::Provider {
            provider: "gemini".into(),
            status: err_obj
                .get("code")
                .and_then(Value::as_u64)
                .map(|c| c as u16),
            message: msg.to_string(),
        });
    }

    let mut deltas = Vec::new();

    if let Some(parts) = payload
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
    {
        for (idx, part) in parts.iter().enumerate() {
            if let Some(sig) = part.get("thoughtSignature").and_then(Value::as_str)
                && !sig.is_empty()
            {
                deltas.push(NormalizedStreamDelta::ReasoningSignature {
                    key: "gemini_thought_signature".into(),
                    value: sig.to_string(),
                });
            }

            let is_thought = part
                .get("thought")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                if is_thought {
                    deltas.push(NormalizedStreamDelta::ThinkingDelta {
                        text: text.to_string(),
                    });
                } else {
                    deltas.push(NormalizedStreamDelta::TextDelta {
                        text: text.to_string(),
                    });
                }
            }

            if let Some(fc) = part.get("functionCall") {
                let name = fc
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let call_id = fc
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("call_{}", ulid::Ulid::new()));
                deltas.push(NormalizedStreamDelta::ToolCallStart {
                    index: idx,
                    call_id,
                    name,
                });
                if let Some(args) = fc.get("args") {
                    let args_str = serde_json::to_string(args).unwrap_or_else(|_| "{}".into());
                    deltas.push(NormalizedStreamDelta::ToolCallArgsDelta {
                        index: idx,
                        args_delta: args_str,
                    });
                }
            }
        }
    }

    if let Some(meta) = payload.get("usageMetadata") {
        let input_tokens = meta.get("promptTokenCount").and_then(Value::as_u64);
        let candidates_tokens = meta.get("candidatesTokenCount").and_then(Value::as_u64);
        let thoughts_tokens = meta.get("thoughtsTokenCount").and_then(Value::as_u64);
        let output_tokens = match (candidates_tokens, thoughts_tokens) {
            (Some(c), Some(t)) => Some(c.saturating_add(t)),
            (Some(c), None) => Some(c),
            (None, Some(t)) => Some(t),
            (None, None) => None,
        };
        if input_tokens.is_some() || output_tokens.is_some() {
            deltas.push(NormalizedStreamDelta::Usage {
                input_tokens,
                output_tokens,
            });
        }
    }

    Ok(deltas)
}
