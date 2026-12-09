//! Anthropic Messages API message translation with `turn_timestamp` folding
//! and `anthropic_signature` continuity.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::context::sanitizer::timestamp::fold_system_injections_for_strict_roles;
use crate::context::types::{ContentBlock, MessageRole, SessionMessage};

/// Translates sanitized messages into Anthropic `/v1/messages` `messages` blocks,
/// folding `turn_timestamp` into the subsequent `user` turn and converting `role: "tool"`
/// into `user` `tool_result` blocks.
#[must_use]
pub fn build_anthropic_messages(
    messages: &[SessionMessage],
    media_base64: &HashMap<String, String>,
    supports_vision: bool,
) -> Vec<Value> {
    let folded = fold_system_injections_for_strict_roles(messages);
    let mut out = Vec::with_capacity(folded.len());

    for msg in folded {
        match msg.role {
            MessageRole::System => {}

            MessageRole::User | MessageRole::Tool => {
                let mut blocks = Vec::new();
                for block in &msg.content {
                    match block {
                        ContentBlock::Text { text } if !text.is_empty() => {
                            blocks.push(json!({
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
                                blocks.push(json!({
                                    "type": "image",
                                    "source": {
                                        "type": "base64",
                                        "media_type": mime_type,
                                        "data": b64,
                                    }
                                }));
                            } else {
                                blocks.push(json!({
                                    "type": "text",
                                    "text": format!("[Attached file: {filename} ({mime_type})]"),
                                }));
                            }
                        }
                        ContentBlock::ToolResult {
                            tool_use_id,
                            content,
                            is_error,
                            ..
                        } => {
                            blocks.push(json!({
                                "type": "tool_result",
                                "tool_use_id": tool_use_id,
                                "content": content,
                                "is_error": is_error,
                            }));
                        }
                        _ => {}
                    }
                }
                if !blocks.is_empty() {
                    out.push(json!({
                        "role": "user",
                        "content": blocks,
                    }));
                }
            }

            MessageRole::Assistant => {
                let mut blocks = Vec::new();
                for block in &msg.content {
                    match block {
                        ContentBlock::Thinking {
                            text,
                            provider_meta,
                        } => {
                            // Anthropic requires the cryptographic `signature` to replay a
                            // `thinking` block; omit signature-less blocks from prior turns.
                            if let Some(sig) = provider_meta
                                .as_ref()
                                .and_then(|m| m.get("anthropic_signature"))
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                            {
                                blocks.push(json!({
                                    "type": "thinking",
                                    "thinking": text,
                                    "signature": sig,
                                }));
                            }
                        }
                        ContentBlock::Text { text } if !text.is_empty() => {
                            blocks.push(json!({
                                "type": "text",
                                "text": text,
                            }));
                        }
                        ContentBlock::ToolUse {
                            id, name, input, ..
                        } => {
                            blocks.push(json!({
                                "type": "tool_use",
                                "id": id,
                                "name": name,
                                "input": input,
                            }));
                        }
                        _ => {}
                    }
                }
                if !blocks.is_empty() {
                    out.push(json!({
                        "role": "assistant",
                        "content": blocks,
                    }));
                }
            }
        }
    }

    out
}
