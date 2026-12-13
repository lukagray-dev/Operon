//! SSE `StreamAssembler` accumulating normalized deltas into canonical `ContentBlock`s.
//!
//! What this file does:
//! - Buffers streamed reasoning text, opaque `provider_meta` signatures (`anthropic_signature`,
//!   `gemini_thought_signature`), visible Markdown text, and incremental tool-call JSON arguments.
//! - Translates incoming [`NormalizedStreamDelta`] items into live [`SessionEvent`]s while
//!   tracking `before_content_index` for `WorkSpan` placement.
//!
//! How it connects:
//! - Fed by `session::runner::http` and `context::normalize::parse_sse_data_line`.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::context::types::{ContentBlock, MessageUsage};
use crate::events::SessionEvent;
use crate::tools::shared::parse_tool_arguments_json;

use super::NormalizedStreamDelta;

/// Buffered partial tool invocation accumulated across SSE argument chunks.
#[derive(Debug, Clone, Default)]
pub struct PendingToolCall {
    /// Tool call correlation ID.
    pub id: String,
    /// Canonical tool name.
    pub name: String,
    /// Concatenated raw JSON argument string.
    pub args_json: String,
}

/// Stateful accumulator turning normalized provider SSE deltas into [`SessionEvent`]s
/// and persisted [`ContentBlock`]s.
#[derive(Debug, Default)]
pub struct StreamAssembler {
    thinking_text: String,
    provider_meta: BTreeMap<String, Value>,
    visible_text: String,
    tool_calls: BTreeMap<usize, PendingToolCall>,
    latest_usage: Option<MessageUsage>,
    text_started: bool,
    before_text_content_index: Option<usize>,
}

impl StreamAssembler {
    /// Creates an empty [`StreamAssembler`] for a single provider turn.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Processes a single [`NormalizedStreamDelta`], updating internal buffers and
    /// returning zero or more [`SessionEvent`]s to emit immediately to the UI.
    pub fn push_delta(&mut self, delta: NormalizedStreamDelta) -> Vec<SessionEvent> {
        let mut events = Vec::new();
        match delta {
            NormalizedStreamDelta::ThinkingDelta { text } => {
                if !text.is_empty() {
                    self.thinking_text.push_str(&text);
                    events.push(SessionEvent::ThinkingDelta { text });
                }
            }
            NormalizedStreamDelta::ReasoningSignature { key, value } => {
                if !key.trim().is_empty() && !value.is_empty() {
                    self.provider_meta.insert(key, Value::String(value));
                }
            }
            NormalizedStreamDelta::TextDelta { text } => {
                if !text.is_empty() {
                    if !self.text_started {
                        self.text_started = true;
                        let idx = usize::from(
                            !self.thinking_text.is_empty() || !self.provider_meta.is_empty(),
                        );
                        self.before_text_content_index = Some(idx);
                    }
                    self.visible_text.push_str(&text);
                    events.push(SessionEvent::TextDelta { text });
                }
            }
            NormalizedStreamDelta::ToolCallStart {
                index,
                call_id,
                name,
            } => {
                let entry = self.tool_calls.entry(index).or_default();
                if !call_id.is_empty() {
                    entry.id = call_id.clone();
                }
                if !name.is_empty() {
                    entry.name = name.clone();
                }
                // `ask_question` renders its own interactive AskCard via `SessionEvent::AskQuestion`
                // rather than a spinning tool row inside `WorkGroup`.
                if !entry.id.is_empty() && !entry.name.is_empty() && entry.name != "ask_question" {
                    events.push(SessionEvent::ToolCallStart {
                        call_id: entry.id.clone(),
                        name: entry.name.clone(),
                    });
                }
            }
            NormalizedStreamDelta::ToolCallArgsDelta { index, args_delta } => {
                let entry = self.tool_calls.entry(index).or_default();
                entry.args_json.push_str(&args_delta);
            }
            NormalizedStreamDelta::Usage {
                input_tokens,
                output_tokens,
            } => {
                let prev = self.latest_usage.unwrap_or_default();
                self.latest_usage = Some(MessageUsage {
                    input_tokens: input_tokens.unwrap_or(prev.input_tokens),
                    output_tokens: output_tokens.unwrap_or(prev.output_tokens),
                });
            }
            NormalizedStreamDelta::Done => {}
        }
        events
    }

    /// Returns `true` if at least one visible text character has streamed so far.
    #[must_use]
    pub fn has_visible_text(&self) -> bool {
        self.text_started
    }

    /// Returns the index in `SessionMessage.content` where visible text started (if any).
    #[must_use]
    pub fn before_content_index(&self) -> usize {
        self.before_text_content_index.unwrap_or_else(|| {
            usize::from(!self.thinking_text.is_empty() || !self.provider_meta.is_empty())
        })
    }

    /// Returns the accumulated visible assistant Markdown text.
    #[must_use]
    pub fn visible_text(&self) -> &str {
        &self.visible_text
    }

    /// Returns the latest provider-reported usage, if the provider emitted usage metrics.
    #[must_use]
    pub fn usage(&self) -> Option<MessageUsage> {
        self.latest_usage
    }

    /// Emits `ToolCallArgsReady` notifications for completed non-`ask_question` tool calls
    /// right as the SSE stream finishes.
    #[must_use]
    pub fn ready_tool_call_events(&self) -> Vec<SessionEvent> {
        self.tool_calls
            .values()
            .filter(|tc| !tc.name.is_empty() && tc.name != "ask_question")
            .map(|tc| SessionEvent::ToolCallArgsReady {
                call_id: tc.id.clone(),
                name: tc.name.clone(),
                args_json: if tc.args_json.trim().is_empty() {
                    "{}".to_string()
                } else {
                    tc.args_json.clone()
                },
            })
            .collect()
    }

    /// Consumes the assembler and flushes canonical persisted [`ContentBlock`]s
    /// (`Thinking` -> `Text` -> `ToolUse`).
    #[must_use]
    pub fn into_content_blocks(self) -> (Vec<ContentBlock>, Option<MessageUsage>) {
        let mut blocks = Vec::new();

        if !self.thinking_text.is_empty() || !self.provider_meta.is_empty() {
            blocks.push(ContentBlock::Thinking {
                text: self.thinking_text,
                provider_meta: if self.provider_meta.is_empty() {
                    None
                } else {
                    Some(self.provider_meta)
                },
            });
        }

        if !self.visible_text.is_empty() {
            blocks.push(ContentBlock::Text {
                text: self.visible_text,
            });
        }

        for (_, tc) in self.tool_calls {
            if tc.name.is_empty() {
                continue;
            }
            let input: Value = parse_tool_arguments_json(&tc.args_json);
            blocks.push(ContentBlock::ToolUse {
                id: if tc.id.is_empty() {
                    format!("call_{}", ulid::Ulid::new())
                } else {
                    tc.id
                },
                name: tc.name,
                input,
                permission: None,
                subagent_session_id: None,
            });
        }

        (blocks, self.latest_usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembles_thinking_signature_text_and_usage() {
        let mut asm = StreamAssembler::new();
        let ev1 = asm.push_delta(NormalizedStreamDelta::ThinkingDelta {
            text: "Step 1. ".into(),
        });
        assert_eq!(ev1.len(), 1);
        asm.push_delta(NormalizedStreamDelta::ReasoningSignature {
            key: "anthropic_signature".into(),
            value: "sig_xyz".into(),
        });
        let ev2 = asm.push_delta(NormalizedStreamDelta::TextDelta {
            text: "Final answer.".into(),
        });
        assert_eq!(ev2.len(), 1);
        asm.push_delta(NormalizedStreamDelta::Usage {
            input_tokens: Some(420),
            output_tokens: Some(35),
        });

        assert_eq!(asm.before_content_index(), 1);
        let (blocks, usage) = asm.into_content_blocks();
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            usage,
            Some(MessageUsage {
                input_tokens: 420,
                output_tokens: 35,
            })
        );
        match &blocks[0] {
            ContentBlock::Thinking { provider_meta, .. } => {
                assert_eq!(
                    provider_meta.as_ref().unwrap()["anthropic_signature"],
                    "sig_xyz"
                );
            }
            other => panic!("expected thinking block, got {other:?}"),
        }
    }

    #[test]
    fn preserves_malformed_tool_args_diagnostic_instead_of_silently_replacing_with_empty_object() {
        let mut asm = StreamAssembler::new();
        asm.push_delta(NormalizedStreamDelta::ToolCallStart {
            index: 0,
            call_id: "call_bad".into(),
            name: "edit_file".into(),
        });
        asm.push_delta(NormalizedStreamDelta::ToolCallArgsDelta {
            index: 0,
            args_delta: "{\"operations\": [{\"path\": \"a.rs\",}]}" .into(),
        });

        let (blocks, _) = asm.into_content_blocks();
        assert_eq!(blocks.len(), 1);
        match &blocks[0] {
            ContentBlock::ToolUse { input, .. } => {
                assert!(
                    crate::tools::shared::check_malformed_tool_args("edit_file", input).is_some(),
                    "malformed args should preserve diagnostic error banner"
                );
            }
            other => panic!("expected tool use block, got {other:?}"),
        }
    }
}
