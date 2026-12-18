//! Canonical `ContentBlock`, `SessionMessage`, `WorkSpan`, `InitialSnapshot`,
//! `SessionContextState`, `TodoItem`, `SourceEntry`, and `SessionBundle` types.
//!
//! What this file does:
//! - Defines the single provider-agnostic conversation and session schema persisted
//!   on disk under `~/.operon/sessions/` and streamed over `operon-bridge`.
//! - Matches `docs/SYSTEM-PROMPT-AND-SESSIONS.md` and `apps/ui/src/ts/shared/types.ts` 1:1
//!   so switching LLM providers mid-session works seamlessly and the UI renders one format.
//!
//! How it connects:
//! - Read and written by `session::store`, sanitized by `context::sanitizer`,
//!   translated into wire JSON by `context::normalize`, and inspected by `operon-bridge`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::schema::{HostKind, PermissionPolicyDecision, SessionMode};

/// Current schema version for persisted session bundle JSON files (`<session-id>.json`).
pub const SESSION_BUNDLE_SCHEMA_VERSION: u32 = 1;

/// Default sliding-window compaction threshold (`95%` of `context_window_limit`).
pub const DEFAULT_COMPACTION_THRESHOLD_RATIO: f64 = 0.95;

/// Supported reasoning effort levels passed from the UI prompt footer (`session.send`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    /// Disable extended thinking / reasoning tokens.
    Off,
    /// Low reasoning budget / effort.
    Low,
    /// Balanced reasoning budget / effort.
    #[default]
    Medium,
    /// Maximum reasoning budget / effort.
    High,
}

/// Permission audit record embedded inside persisted `tool_use` content blocks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRecord {
    /// Effective decision evaluated before execution (`allow`, `ask`, or `deny`).
    pub decision: PermissionPolicyDecision,
    /// Optional human-readable policy scope (e.g., `"allowed_directory"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

/// Canonical provider-agnostic content block stored inside every `SessionMessage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    /// Plain text or Markdown output (including `[[n]]` citations in Research mode).
    Text {
        /// UTF-8 Markdown or plain text content.
        text: String,
    },
    /// Model reasoning / chain-of-thought block.
    Thinking {
        /// Reasoning text shown inside the collapsible WorkGroup trace.
        text: String,
        /// Provider-specific opaque metadata (e.g., `anthropic_signature`,
        /// `gemini_thought_signature`) preserved for same-provider continuity and
        /// stripped automatically when switching providers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_meta: Option<BTreeMap<String, Value>>,
    },
    /// Normalized tool invocation emitted by an assistant turn.
    ToolUse {
        /// Tool call correlation identifier.
        id: String,
        /// Canonical tool name.
        name: String,
        /// JSON object arguments for the tool.
        input: Value,
        /// Optional policy decision audit record (stripped before LLM wire transmission).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission: Option<PermissionRecord>,
        /// Optional child subagent session ID (`sub_<ULID>`) for `subagent` tool calls.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_session_id: Option<String>,
    },
    /// Normalized raw-text tool execution output returned in a `role: "tool"` turn.
    ToolResult {
        /// Matching `ToolUse.id`.
        tool_use_id: String,
        /// Canonical tool name (required by Gemini `functionResponse`).
        name: String,
        /// Pure raw-text tool output (never serialized JSON).
        content: String,
        /// Whether tool execution failed.
        is_error: bool,
        /// Execution duration in milliseconds, if measured.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// Assigned `[n]` source indices in AI Research mode (`web_search` / `web_fetch`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        assigned_source_indices: Option<Vec<u32>>,
        /// UI-only per-file execution metadata.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        file_outcomes: Vec<crate::session::store::activity::FileOutcome>,
    },
    /// Reference to an uploaded binary attachment `<media_id>.media` in the session folder.
    MediaRef {
        /// Attachment identifier (`med_<ULID>`).
        media_id: String,
        /// Detected IANA MIME type (e.g., `"image/png"`).
        mime_type: String,
        /// Original filename supplied by the client.
        filename: String,
        /// Decoded byte size on disk.
        size_bytes: u64,
    },
}

/// Logical author role for a persisted `SessionMessage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    /// Runtime system injection (`turn_timestamp` or `compaction` checkpoint).
    System,
    /// User prompt or multimodal turn.
    User,
    /// LLM assistant response or tool-call request.
    Assistant,
    /// Tool execution results returned back to the model.
    Tool,
}

/// Structural classification of a `SessionMessage` inside `<session-id>.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    /// Standard user or assistant conversation message.
    Message,
    /// Lightweight per-turn date/time system injection immediately preceding a user turn.
    TurnTimestamp,
    /// Non-destructive sliding-window compaction summary checkpoint.
    Compaction,
    /// Tool output message (`role: "tool"`) pairing results with prior `tool_use` calls.
    ToolResult,
}

/// Per-message user rating stored on `role: "assistant"` turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageFeedbackValue {
    /// Positive rating (`like`).
    Like,
    /// Negative rating (`dislike`).
    Dislike,
}

/// Token consumption metrics recorded on completed assistant turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MessageUsage {
    /// Prompt/input tokens consumed (from provider usage or `bpe-openai` fallback).
    pub input_tokens: u64,
    /// Completion/output tokens generated.
    pub output_tokens: u64,
}

/// Antigravity-style thinking/tool work-span timer persisted on assistant messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkSpan {
    /// Unique span ID within the turn (e.g., `"span_01"`).
    pub id: String,
    /// ISO-8601 UTC start timestamp.
    pub started_at: String,
    /// ISO-8601 UTC end timestamp when visible text began streaming.
    pub ended_at: String,
    /// Elapsed wall-clock duration in milliseconds.
    pub duration_ms: u64,
    /// Index in `SessionMessage.content` immediately above which the `Worked for Ns` pill renders.
    pub before_content_index: usize,
}

/// Metadata attached to `kind: "compaction"` system checkpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionRecord {
    /// Prompt token count prior to compaction.
    pub tokens_before: u64,
    /// Prompt token count after replacing the compacted slice with `summary`.
    pub tokens_after: u64,
    /// Concise Markdown continuation summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// Single persisted conversation turn inside `<session-id>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionMessage {
    /// Unique message identifier (`msg_<ULID>`).
    pub id: String,
    /// Turn role (`system`, `user`, `assistant`, or `tool`).
    pub role: MessageRole,
    /// Message structural kind (`message`, `turn_timestamp`, `compaction`, `tool_result`).
    pub kind: MessageKind,
    /// ISO-8601 UTC creation timestamp.
    pub timestamp: String,
    /// Provider ID that generated this assistant turn (`None` for user/system/tool).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Model ID that generated this assistant turn (`None` for user/system/tool).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Mutually exclusive feedback rating (`"like"` | `"dislike"` | `null`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<MessageFeedbackValue>,
    /// Timestamp when `feedback` was last toggled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback_updated_at: Option<String>,
    /// Provider-reported (or fallback BPE) token usage for assistant turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<MessageUsage>,
    /// Persisted `Worked for Ns` span timers (UI-only metadata, stripped before LLM calls).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_spans: Option<Vec<WorkSpan>>,
    /// Grounded citation indices (`[[1]]`, `[[2]]`) verified in AI Research responses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cited_source_indices: Option<Vec<u32>>,
    /// Compaction metadata when `kind == MessageKind::Compaction`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction: Option<CompactionRecord>,
    /// Ordered canonical content blocks belonging to this turn.
    pub content: Vec<ContentBlock>,
}

/// Serialized tool definition captured in `initial_snapshot.loaded_tools`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadedTool {
    /// Canonical tool name (e.g., `"read_files"`, `"web_search"`).
    pub name: String,
    /// Origin of the tool (`"builtin"` or `"mcp:<server_id>"`).
    pub source: String,
    /// Resolved policy decision (`allow`, `ask`, or `deny`).
    pub permission: PermissionPolicyDecision,
    /// Model-facing tool usage guidance.
    pub description: String,
    /// JSON Schema describing expected arguments.
    pub input_schema: Value,
}

/// Immutable session boot snapshot captured at `session.create` and preserved across compactions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InitialSnapshot {
    /// ISO-8601 UTC timestamp when the snapshot was captured.
    pub captured_at: String,
    /// Local calendar date (`YYYY-MM-DD`).
    pub date: String,
    /// Local clock time and timezone (`HH:MM:SS TZ`).
    pub time: String,
    /// Host operating system (`"windows"`, `"macos"`, `"linux"`, `"android"`, `"ios"`).
    pub os: String,
    /// Resolved project/default workspace directory (`None` in AI Research mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_dir: Option<String>,
    /// Snapshot of `permissions.json -> allowed_directories` at boot.
    #[serde(default)]
    pub allowed_directories: Vec<String>,
    /// Whether `~/.operon/memory/SOUL.md` existed and was injected.
    pub soul_md_present: bool,
    /// Resolved `<workspace_dir>/AGENTS.md` or `OPERON.md` path if loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_md_path: Option<String>,
    /// Complete assembled system prompt sent on every LLM call.
    pub system_prompt: String,
    /// Tools permitted and loaded for this session (empty in Phase 3; populated in Phases 4+).
    #[serde(default)]
    pub loaded_tools: Vec<LoadedTool>,
}

/// Context window consumption and sliding-compaction state persisted per session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionContextState {
    /// Effective context window ceiling for the active model.
    pub context_window_limit: u64,
    /// Authoritative input token count from the most recent completed assistant turn.
    pub last_input_tokens: u64,
    /// Fraction (`0.95`) at which sliding compaction triggers automatically.
    pub compaction_threshold_ratio: f64,
    /// Index in `messages` from which LLM payloads begin (advances on compaction).
    pub active_from_message_index: usize,
}

impl Default for SessionContextState {
    fn default() -> Self {
        Self {
            context_window_limit: 128_000,
            last_input_tokens: 0,
            compaction_threshold_ratio: DEFAULT_COMPACTION_THRESHOLD_RATIO,
            active_from_message_index: 0,
        }
    }
}

/// Lifecycle state for a session-scoped todo item (`todo_create` / `todo_update`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    /// Not started yet.
    Pending,
    /// Currently being worked on.
    InProgress,
    /// Finished.
    Completed,
}

/// Session-scoped task entry persisted inside Work / Connector bundles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    /// Unique todo identifier (`todo_01`).
    pub id: String,
    /// Actionable task description.
    pub content: String,
    /// Current status.
    pub status: TodoStatus,
}

/// Grounded web source entry stored in AI Research (`res_<ULID>`) sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceEntry {
    /// 1-based citation index referenced as `[[n]]` in Markdown.
    pub index: u32,
    /// Page title.
    pub title: String,
    /// Canonical normalized URL.
    pub url: String,
    /// Host domain name for UI source cards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// Short search result snippet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    /// Favicon URL for UI source preview cards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon_url: Option<String>,
    /// Whether `web_fetch` retrieved full readable Markdown for this source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_full_text: Option<bool>,
}

/// Lineage metadata recorded on sibling sessions created via `session.fork`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkedFromMetadata {
    /// Source session ID that was forked.
    pub session_id: String,
    /// Target message ID up to which history was cloned.
    pub message_id: String,
    /// ISO-8601 UTC timestamp of the fork operation.
    pub forked_at: String,
}

/// Full session bundle persisted at `~/.operon/sessions/.../<session-id>.json`.
///
/// Matches `SessionBundle` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionBundle {
    /// Schema version (`1`).
    pub version: u32,
    /// Session identifier (`res_<ULID>`, `wrk_<ULID>`, `chn_<ULID>`, or `sub_<ULID>`).
    pub id: String,
    /// Human-readable session title.
    pub title: String,
    /// Execution mode (`"work"` or `"research"`).
    pub mode: SessionMode,
    /// Originating UI surface (`null` for connector/cron sessions).
    pub host: Option<HostKind>,
    /// Originating MCP connector server ID if `chn_<ULID>`, else `null`.
    pub connector_id: Option<String>,
    /// Originating peer sender ID for connector sessions, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector_peer_id: Option<String>,
    /// Connector IDs selected for this Work session. Connections stay on the host.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub mcp_server_ids: std::collections::BTreeSet<String>,
    /// Parent session ID when this bundle represents a `sub_<ULID>` subagent trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// Fork lineage metadata (`null` for original sessions).
    #[serde(default)]
    pub forked_from: Option<ForkedFromMetadata>,
    /// Project or default workspace directory (`null` in Research or unassigned Work).
    pub workspace_dir: Option<String>,
    /// Most recent provider ID used in this session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Most recent model ID used in this session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// ISO-8601 UTC creation timestamp.
    pub created_at: String,
    /// ISO-8601 UTC last-updated timestamp.
    pub updated_at: String,
    /// Session-scoped todos (`None` for Research sessions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub todos: Option<Vec<TodoItem>>,
    /// Sliding compaction and token budget state.
    pub context: SessionContextState,
    /// Immutable boot snapshot containing system prompt & loaded tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_snapshot: Option<InitialSnapshot>,
    /// Grounded web search source registry (`Some` for Research sessions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<SourceEntry>>,
    /// Complete chronological conversation and tool log (never truncated on compaction).
    pub messages: Vec<SessionMessage>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_blocks_and_session_bundle_roundtrip_matching_ts_contract() {
        let mut meta = BTreeMap::new();
        meta.insert(
            "anthropic_signature".into(),
            Value::String("sig_abc".into()),
        );

        let bundle = SessionBundle {
            version: SESSION_BUNDLE_SCHEMA_VERSION,
            id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0".into(),
            title: "Test Session".into(),
            mode: SessionMode::Work,
            host: Some(HostKind::Desktop),
            connector_id: None,
            connector_peer_id: None,
            mcp_server_ids: Default::default(),
            parent_session_id: None,
            forked_from: None,
            workspace_dir: Some("D:\\Operon".into()),
            provider: Some("anthropic".into()),
            model: Some("claude-sonnet-4-6".into()),
            created_at: "2026-12-09T06:00:00Z".into(),
            updated_at: "2026-12-09T06:01:00Z".into(),
            todos: Some(vec![TodoItem {
                id: "todo_01".into(),
                content: "Verify context types".into(),
                status: TodoStatus::InProgress,
            }]),
            context: SessionContextState::default(),
            initial_snapshot: Some(InitialSnapshot {
                captured_at: "2026-12-09T06:00:00Z".into(),
                date: "2026-12-09".into(),
                time: "11:30:00 IST".into(),
                os: "windows".into(),
                workspace_dir: Some("D:\\Operon".into()),
                allowed_directories: vec!["~/.operon/workspace".into()],
                soul_md_present: true,
                agents_md_path: Some("D:\\Operon\\AGENTS.md".into()),
                system_prompt: "=== MASTER INSTRUCTIONS ===".into(),
                loaded_tools: vec![],
            }),
            sources: None,
            messages: vec![SessionMessage {
                id: "msg_01".into(),
                role: MessageRole::Assistant,
                kind: MessageKind::Message,
                timestamp: "2026-12-09T06:01:00Z".into(),
                provider: Some("anthropic".into()),
                model: Some("claude-sonnet-4-6".into()),
                feedback: Some(MessageFeedbackValue::Like),
                feedback_updated_at: Some("2026-12-09T06:01:05Z".into()),
                usage: Some(MessageUsage {
                    input_tokens: 1200,
                    output_tokens: 85,
                }),
                work_spans: Some(vec![WorkSpan {
                    id: "span_01".into(),
                    started_at: "2026-12-09T06:00:55Z".into(),
                    ended_at: "2026-12-09T06:01:00Z".into(),
                    duration_ms: 5000,
                    before_content_index: 1,
                }]),
                cited_source_indices: None,
                compaction: None,
                content: vec![
                    ContentBlock::Thinking {
                        text: "Thinking carefully".into(),
                        provider_meta: Some(meta),
                    },
                    ContentBlock::Text {
                        text: "Done!".into(),
                    },
                ],
            }],
        };

        let json = serde_json::to_value(&bundle).expect("serialize bundle");
        assert_eq!(json["version"], 1);
        assert_eq!(json["messages"][0]["feedback"], "like");
        assert_eq!(json["messages"][0]["content"][0]["type"], "thinking");
        assert_eq!(json["messages"][0]["content"][1]["type"], "text");

        let parsed: SessionBundle = serde_json::from_value(json).expect("deserialize bundle");
        assert_eq!(parsed, bundle);
    }
}
