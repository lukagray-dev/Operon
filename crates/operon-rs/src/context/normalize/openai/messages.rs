//! OpenAI-compatible message translation (`openai`, `openrouter`, `groq`, `deepseek`,
//! `mistral`, `moonshot`, `qwen`, `nvidia`, `huggingface`, `ollama`, `custom`).

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::context::sanitizer::timestamp::extract_plain_text;
use crate::context::types::{ContentBlock, MessageKind, MessageRole, SessionMessage};

/// Translates `system_prompt` and sanitized `messages` into an OpenAI Chat Completions
/// `messages` JSON array (supporting text, base64 `image_url`, `tool_calls`, and `role: "tool"`).
#[must_use]
pub fn build_openai_messages(
    system_prompt: &str,
    messages: &[SessionMessage],
    media_base64: &HashMap<String, String>,
    supports_vision: bool,
) -> Vec<Value> {
    let mut out = Vec::with_capacity(messages.len() + 1);

    if !system_prompt.trim().is_empty() {
        out.push(json!({
            "role": "system",
            "content": system_prompt,
        }));
    }

    for msg in messages {
        match msg.role {
            MessageRole::System => {
                let text = extract_plain_text(msg);
                if !text.trim().is_empty() {
                    let content = if msg.kind == MessageKind::Compaction {
                        format!("=== SESSION COMPACTION CHECKPOINT ===\n{}", text.trim())
                    } else {
                        text
                    };
                    out.push(json!({
                        "role": "system",
                        "content": content,
                    }));
                }
            }

            MessageRole::User => {
                let mut parts: Vec<Value> = Vec::new();
                for block in &msg.content {
                    match block {
                        ContentBlock::Text { text } if !text.is_empty() => {
                            parts.push(json!({
                                "type": "text",
                                "text": text,
                            }));
                        }
                        ContentBlock::MediaRef {
                            media_id,
                            mime_type,
                            filename,
                            ..
                        } => {
                            if supports_vision
                                && mime_type.starts_with("image/")
                                && let Some(b64) = media_base64.get(media_id)
                            {
                                parts.push(json!({
                                    "type": "image_url",
                                    "image_url": {
                                        "url": format!("data:{mime_type};base64,{b64}")
                                    }
                                }));
                            } else {
                                parts.push(json!({
                                    "type": "text",
                                    "text": format!("[Attached file: {filename} ({mime_type})]"),
                                }));
                            }
                        }
                        _ => {}
                    }
                }

                // Prefer compact string content when there is only text (maximizes local/compat server support).
                if parts.len() == 1
                    && parts[0].get("type").and_then(Value::as_str) == Some("text")
                {
                    out.push(json!({
                        "role": "user",
                        "content": parts[0]["text"],
                    }));
                } else if !parts.is_empty() {
                    out.push(json!({
                        "role": "user",
                        "content": parts,
                    }));
                }
            }

            MessageRole::Assistant => {
                let mut text_parts = Vec::new();
                let mut tool_calls = Vec::new();

                for block in &msg.content {
                    match block {
                        ContentBlock::Text { text } if !text.is_empty() => {
                            text_parts.push(text.as_str());
                        }
                        ContentBlock::ToolUse {
                            id, name, input, ..
                        } => {
                            let args_str = serde_json::to_string(input)
                                .unwrap_or_else(|_| "{}".to_string());
                            tool_calls.push(json!({
                                "id": id,
                                "type": "function",
                                "function": {
                                    "name": name,
                                    "arguments": args_str,
                                }
                            }));
                        }
                        _ => {}
                    }
                }

                let mut obj = serde_json::Map::new();
                obj.insert("role".into(), json!("assistant"));
                if !text_parts.is_empty() {
                    obj.insert("content".into(), json!(text_parts.join("\n\n")));
                } else if !tool_calls.is_empty() {
                    obj.insert("content".into(), Value::Null);
                }
                if !tool_calls.is_empty() {
                    obj.insert("tool_calls".into(), Value::Array(tool_calls));
                }
                if obj.contains_key("content") || obj.contains_key("tool_calls") {
                    out.push(Value::Object(obj));
                }
            }

            MessageRole::Tool => {
                let mut media_parts: Vec<Value> = Vec::new();
                for block in &msg.content {
                    match block {
                        ContentBlock::ToolResult {
                            tool_use_id,
                            content,
                            ..
                        } => {
                            out.push(json!({
                                "role": "tool",
                                "tool_call_id": tool_use_id,
                                "content": content,
                            }));
                        }
                        ContentBlock::MediaRef {
                            media_id,
                            mime_type,
                            filename,
                            ..
                        } => {
                            if supports_vision
                                && mime_type.starts_with("image/")
                                && let Some(b64) = media_base64.get(media_id)
                            {
                                media_parts.push(json!({
                                    "type": "image_url",
                                    "image_url": {
                                        "url": format!("data:{mime_type};base64,{b64}")
                                    }
                                }));
                            } else {
                                media_parts.push(json!({
                                    "type": "text",
                                    "text": format!("[Loaded media: {filename} ({mime_type})]"),
                                }));
                            }
                        }
                        _ => {}
                    }
                }
                if !media_parts.is_empty() {
                    out.push(json!({
                        "role": "user",
                        "content": media_parts,
                    }));
                }
            }
        }
    }

    out
}
