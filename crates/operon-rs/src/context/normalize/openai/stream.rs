//! OpenAI-compatible SSE delta parser (`choices[0].delta` + `usage`).

use serde_json::Value;

use crate::context::normalize::NormalizedStreamDelta;
use crate::error::{OperonError, Result};

/// Parses a single `data:` line from an OpenAI-compatible SSE stream.
///
/// Supports standard `delta.content`, `delta.reasoning_content` (DeepSeek/Qwen/Moonshot/
/// vLLM/Ollama), `delta.reasoning` (OpenRouter/Groq), incremental `delta.tool_calls`,
/// and final-chunk `usage` (`prompt_tokens` / `completion_tokens`).
pub fn parse_sse_data(data: &str) -> Result<Vec<NormalizedStreamDelta>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed == "[DONE]" {
        return Ok(vec![NormalizedStreamDelta::Done]);
    }

    let payload: Value = serde_json::from_str(trimmed).map_err(|err| OperonError::Provider {
        provider: "openai-compatible".into(),
        status: None,
        message: format!("malformed SSE JSON chunk: {err}"),
    })?;

    if let Some(err_obj) = payload.get("error") {
        let msg = err_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("upstream streaming error");
        return Err(OperonError::Provider {
            provider: "openai-compatible".into(),
            status: None,
            message: msg.to_string(),
        });
    }

    let mut deltas = Vec::new();

    if let Some(choices) = payload.get("choices").and_then(Value::as_array)
        && let Some(first) = choices.first()
        && let Some(delta) = first.get("delta")
    {
        if let Some(reasoning) = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
            && !reasoning.is_empty()
        {
            deltas.push(NormalizedStreamDelta::ThinkingDelta {
                text: reasoning.to_string(),
            });
        }

        if let Some(text) = delta.get("content").and_then(Value::as_str)
            && !text.is_empty()
        {
            deltas.push(NormalizedStreamDelta::TextDelta {
                text: text.to_string(),
            });
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                let index = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let call_id = tc
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let name = tc
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();

                if !call_id.is_empty() || !name.is_empty() {
                    deltas.push(NormalizedStreamDelta::ToolCallStart {
                        index,
                        call_id,
                        name,
                    });
                }

                if let Some(args_delta) = tc
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    && !args_delta.is_empty()
                {
                    deltas.push(NormalizedStreamDelta::ToolCallArgsDelta {
                        index,
                        args_delta: args_delta.to_string(),
                    });
                }
            }
        }
    }

    if let Some(usage) = payload.get("usage").filter(|u| u.is_object()) {
        let input_tokens = usage.get("prompt_tokens").and_then(Value::as_u64);
        let output_tokens = usage.get("completion_tokens").and_then(Value::as_u64);
        if input_tokens.is_some() || output_tokens.is_some() {
            deltas.push(NormalizedStreamDelta::Usage {
                input_tokens,
                output_tokens,
            });
        }
    }

    Ok(deltas)
}
