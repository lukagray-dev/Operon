//! Google Gemini `GenerateContent` message translation (`turn_timestamp` folding,
//! `inlineData` media, and `thoughtSignature` preservation).

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::context::sanitizer::timestamp::fold_system_injections_for_strict_roles;
use crate::context::types::{ContentBlock, MessageRole, SessionMessage};

/// Translates sanitized messages into Gemini `contents` (`user` / `model` turns).
#[must_use]
pub fn build_gemini_contents(
    messages: &[SessionMessage],
    media_base64: &HashMap<String, String>,
    supports_vision: bool,
    supports_video: bool,
) -> Vec<Value> {
    let folded = fold_system_injections_for_strict_roles(messages);
    let mut out = Vec::with_capacity(folded.len());

    for msg in folded {
        match msg.role {
            MessageRole::System => {}

            MessageRole::User | MessageRole::Tool => {
                let mut parts = Vec::new();
                for block in &msg.content {
                    match block {
                        ContentBlock::Text { text } if !text.is_empty() => {
                            parts.push(json!({ "text": text }));
                        }
                        ContentBlock::MediaRef {
                            media_id,
                            mime_type,
                            filename,
                            ..
                        } => {
                            let media_allowed = (supports_vision && mime_type.starts_with("image/"))
                                || (supports_video && mime_type.starts_with("video/"));
                            if media_allowed
                                && let Some(b64) = media_base64.get(media_id)
                            {
                                parts.push(json!({
                                    "inlineData": {
                                        "mimeType": mime_type,
                                        "data": b64,
                                    }
                                }));
                            } else {
                                parts.push(json!({
                                    "text": format!("[Attached file: {filename} ({mime_type})]"),
                                }));
                            }
                        }
                        ContentBlock::ToolResult {
                            name,
                            content,
                            is_error,
                            ..
                        } => {
                            parts.push(json!({
                                "functionResponse": {
                                    "name": name,
                                    "response": {
                                        "is_error": is_error,
                                        "content": content,
                                    }
                                }
                            }));
                        }
                        _ => {}
                    }
                }
                if !parts.is_empty() {
                    out.push(json!({
                        "role": "user",
                        "parts": parts,
                    }));
                }
            }

            MessageRole::Assistant => {
                let mut parts = Vec::new();
                for block in &msg.content {
                    match block {
                        ContentBlock::Thinking {
                            text,
                            provider_meta,
                        } => {
                            let mut part = serde_json::Map::new();
                            part.insert("thought".into(), json!(true));
                            part.insert("text".into(), json!(text));
                            if let Some(sig) = provider_meta
                                .as_ref()
                                .and_then(|m| m.get("gemini_thought_signature"))
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                            {
                                part.insert("thoughtSignature".into(), json!(sig));
                            }
                            parts.push(Value::Object(part));
                        }
                        ContentBlock::Text { text } if !text.is_empty() => {
                            parts.push(json!({ "text": text }));
                        }
                        ContentBlock::ToolUse { name, input, .. } => {
                            parts.push(json!({
                                "functionCall": {
                                    "name": name,
                                    "args": input,
                                }
                            }));
                        }
                        _ => {}
                    }
                }
                if !parts.is_empty() {
                    out.push(json!({
                        "role": "model",
                        "parts": parts,
                    }));
                }
            }
        }
    }

    out
}
