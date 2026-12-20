//! Canonical `SessionEvent`, `SessionCommand`, and `StorageChangedEvent` types.
//!
//! What this file does:
//! - Mirrors `SessionEventPayload` and `StorageChangedNotification` from
//!   `apps/ui/src/ts/shared/types.ts` 1:1 over serde JSON.
//! - Defines `SessionCommand` so `operon-bridge` can wake suspended approval or
//!   `ask_question` turns without sharing mutable globals.
//!
//! How it connects:
//! - Imported by `session::runner`, `config::watcher`, and `operon-bridge`.

use serde::{Deserialize, Serialize};

/// Streaming event emitted by `operon-rs` for a specific active session turn.
///
/// Serialized with an internal `"type"` tag so JSON matches
/// `SessionEventPayload` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SessionEvent {
    /// Live elapsed timer update (`Working... Ns`) while thinking/tools execute.
    WorkSpanTick {
        /// Identifier of the active work span.
        span_id: String,
        /// Elapsed milliseconds since the span opened.
        duration_ms: u64,
    },
    /// Streamed reasoning/chain-of-thought delta.
    ThinkingDelta {
        /// Incremental reasoning text chunk.
        text: String,
    },
    /// Signals that the model started emitting a tool call.
    ToolCallStart {
        /// Provider or generated tool call ID.
        call_id: String,
        /// Canonical tool name.
        name: String,
    },
    /// Signals that full JSON arguments for a tool call have finished streaming.
    ToolCallArgsReady {
        /// Matching tool call ID.
        call_id: String,
        /// Canonical tool name.
        name: String,
        /// Serialized JSON argument object.
        args_json: String,
    },
    /// Incremental progress message emitted while a long-running tool runs.
    ToolCallProgress {
        /// Matching tool call ID.
        call_id: String,
        /// Human-readable status update.
        message: String,
    },
    /// Final raw-text result produced by a tool invocation.
    ToolCallResult {
        /// Matching tool call ID.
        call_id: String,
        /// Canonical tool name.
        name: String,
        /// Whether the tool returned an error banner.
        is_error: bool,
        /// Pure raw-text tool output.
        content: String,
        /// Execution duration in milliseconds, if measured.
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// Assigned `[n]` source indices when AI Research search/fetch tools ran.
        #[serde(skip_serializing_if = "Option::is_none")]
        assigned_source_indices: Option<Vec<u32>>,
        /// UI-only per-file execution metadata.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        file_outcomes: Vec<crate::session::store::activity::FileOutcome>,
    },
    /// Streamed visible assistant Markdown text delta.
    TextDelta {
        /// Incremental Markdown text chunk.
        text: String,
    },
    /// Closes the live `Working...` pill and settles it to `Worked for Ns`.
    WorkSpanClosed {
        /// Identifier of the completed work span.
        span_id: String,
        /// Total span duration in milliseconds.
        duration_ms: u64,
        /// Index inside the assistant message `content` array before which the pill renders.
        #[serde(skip_serializing_if = "Option::is_none")]
        before_content_index: Option<usize>,
    },
    /// Suspends the turn to ask the user a structured clarification question.
    AskQuestion {
        /// Correlation ID echoed back in `ask.respond`.
        request_id: String,
        /// Question text shown to the user.
        question: String,
        /// Predefined choices (the UI appends an "Other" free-text input automatically).
        options: Vec<String>,
        /// Optional child subagent session ID if raised by a subagent.
        #[serde(skip_serializing_if = "Option::is_none")]
        subagent_session_id: Option<String>,
    },
    /// Suspends the turn for a per-tool `"ask"` confirmation prompt.
    ApprovalRequired {
        /// Correlation ID echoed back in `approval.respond`.
        request_id: String,
        /// Tool awaiting confirmation.
        tool: String,
        /// Optional target path associated with the tool call.
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// Human-readable policy explanation.
        reason: String,
        /// Serialized JSON arguments for inspection in the UI card.
        args_json: String,
    },
    /// Suspends an `fs_tool` call targeting a path outside `allowed_directories`.
    OutOfBoundsDirPrompt {
        /// Correlation ID echoed back in `approval.respond`.
        request_id: String,
        /// Filesystem tool awaiting directory authorization.
        tool: String,
        /// Target path outside `allowed_directories`.
        path: String,
        /// Explanation shown in the 3-choice prompt.
        reason: String,
        /// Serialized JSON arguments for inspection in the UI card.
        args_json: String,
    },
    /// Signals that a child subagent worker has started.
    SubagentSpawned {
        /// Parent `tool_use` call ID.
        call_id: String,
        /// Isolated `sub_<ULID>` session identifier.
        subagent_session_id: String,
        /// Short UI card label.
        title: String,
    },
    /// Incremental progress update from a running subagent.
    SubagentProgress {
        /// Child `sub_<ULID>` session identifier.
        subagent_session_id: String,
        /// Status message for the collapsible subagent card.
        message: String,
    },
    /// Signals successful completion of a child subagent.
    SubagentCompleted {
        /// Parent `tool_use` call ID.
        call_id: String,
        /// Child `sub_<ULID>` session identifier.
        subagent_session_id: String,
        /// Final distilled summary returned to the parent turn.
        summary: String,
    },
    /// Signals failure of a child subagent.
    SubagentFailed {
        /// Parent `tool_use` call ID.
        call_id: String,
        /// Child `sub_<ULID>` session identifier.
        subagent_session_id: String,
        /// Diagnostic failure description.
        error: String,
    },
    /// Indicates automatic context compaction has begun.
    CompactionStarted {
        /// Estimated or reported token count prior to compaction.
        tokens_before: u64,
    },
    /// Indicates automatic context compaction completed and moved the active bookmark.
    CompactionOccurred {
        /// Token count before compaction.
        tokens_before: u64,
        /// Token count after compaction.
        tokens_after: u64,
        /// Updated `active_from_message_index` bookmark.
        active_from_message_index: usize,
        /// Generated compaction checkpoint summary.
        summary: String,
    },
    /// Signals that the model's session-scoped todo checklist changed (`todo_create` / `todo_update`).
    TodosUpdated {
        /// Full updated checklist matching `bundle.todos`.
        todos: Vec<crate::context::types::TodoItem>,
    },
    /// Updates the UI context usage gauge after a model response.
    TokenUsageUpdated {
        /// Prompt/input tokens consumed.
        input_tokens: u64,
        /// Completion/output tokens generated.
        output_tokens: u64,
        /// Active model context window ceiling.
        context_window_limit: u64,
    },
    /// Signals that an individual assistant turn finished (before final `Done`).
    TurnComplete,
    /// Signals that the entire request execution finished cleanly.
    Done,
    /// Signals that the active turn was cancelled by user command.
    Cancelled,
    /// Terminal or turn-level error emitted to the UI stream.
    Error {
        /// Human-readable error explanation.
        message: String,
    },
}

/// Inbound control command sent from `operon-bridge` to a running session turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionCommand {
    /// Approves a pending `ApprovalRequired` prompt.
    Approve {
        /// Matching approval `request_id`.
        request_id: String,
    },
    /// Denies a pending `ApprovalRequired` or `OutOfBoundsDirPrompt` prompt.
    Deny {
        /// Matching approval `request_id`.
        request_id: String,
    },
    /// Approves a single out-of-bounds directory tool invocation without persisting.
    AllowDirectoryOnce {
        /// Matching approval `request_id`.
        request_id: String,
    },
    /// Approves an out-of-bounds directory invocation and persists its root to `permissions.json`.
    AllowAndAddDirectory {
        /// Matching approval `request_id`.
        request_id: String,
    },
    /// Supplies the user's answer to a pending `AskQuestion` prompt.
    AskResponse {
        /// Matching question `request_id`.
        request_id: String,
        /// Selected option label or free-text `"Other"` answer.
        answer: String,
    },
    /// Requests cooperative cancellation of the active turn.
    Cancel,
}

/// Logical storage scope affected by a filesystem watcher update (`storage.changed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageScope {
    /// `~/.operon/index.json` session manifest.
    Index,
    /// `~/.operon/config/*.json` settings files.
    Config,
    /// `~/.operon/memory/*.md` persistent memory files.
    Memory,
    /// `~/.operon/sessions/**` conversation bundles.
    Session,
}

/// Debounced notification emitted when `~/.operon/` files change on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageChangedEvent {
    /// Changed paths formatted cleanly for UI listeners.
    pub paths: Vec<String>,
    /// Deduplicated logical scopes touched during the debounce window.
    pub scopes: Vec<StorageScope>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_event_serializes_with_typescript_wire_shape() {
        let samples = vec![
            SessionEvent::WorkSpanTick {
                span_id: "span_01".into(),
                duration_ms: 1200,
            },
            SessionEvent::ThinkingDelta {
                text: "Checking files...".into(),
            },
            SessionEvent::ToolCallStart {
                call_id: "call_1".into(),
                name: "read_file".into(),
            },
            SessionEvent::ToolCallArgsReady {
                call_id: "call_1".into(),
                name: "read_file".into(),
                args_json: r#"{"path":"Cargo.toml"}"#.into(),
            },
            SessionEvent::ToolCallProgress {
                call_id: "call_1".into(),
                message: "Reading...".into(),
            },
            SessionEvent::ToolCallResult {
                call_id: "call_1".into(),
                name: "read_file".into(),
                is_error: false,
                content: "=== Cargo.toml ===".into(),
                duration_ms: Some(12),
                file_outcomes: Vec::new(),
                assigned_source_indices: None,
            },
            SessionEvent::TextDelta {
                text: "Hello".into(),
            },
            SessionEvent::WorkSpanClosed {
                span_id: "span_01".into(),
                duration_ms: 1500,
                before_content_index: Some(1),
            },
            SessionEvent::AskQuestion {
                request_id: "ask_1".into(),
                question: "Proceed?".into(),
                options: vec!["Yes".into(), "No".into()],
                subagent_session_id: None,
            },
            SessionEvent::ApprovalRequired {
                request_id: "perm_1".into(),
                tool: "run_command".into(),
                path: Some("D:\\Operon".into()),
                reason: "Requires confirmation".into(),
                args_json: r#"{"command":"cargo test"}"#.into(),
            },
            SessionEvent::OutOfBoundsDirPrompt {
                request_id: "perm_2".into(),
                tool: "read_file".into(),
                path: "C:\\Other".into(),
                reason: "Outside allowed_directories".into(),
                args_json: r#"{"path":"C:\\Other\\a.txt"}"#.into(),
            },
            SessionEvent::SubagentSpawned {
                call_id: "call_2".into(),
                subagent_session_id: "sub_01".into(),
                title: "Inspect docs".into(),
            },
            SessionEvent::SubagentProgress {
                subagent_session_id: "sub_01".into(),
                message: "Scanning...".into(),
            },
            SessionEvent::SubagentCompleted {
                call_id: "call_2".into(),
                subagent_session_id: "sub_01".into(),
                summary: "Done".into(),
            },
            SessionEvent::SubagentFailed {
                call_id: "call_2".into(),
                subagent_session_id: "sub_01".into(),
                error: "Timed out".into(),
            },
            SessionEvent::CompactionStarted {
                tokens_before: 180_000,
            },
            SessionEvent::CompactionOccurred {
                tokens_before: 180_000,
                tokens_after: 12_000,
                active_from_message_index: 10,
                summary: "Summary".into(),
            },
            SessionEvent::TokenUsageUpdated {
                input_tokens: 4000,
                output_tokens: 300,
                context_window_limit: 200_000,
            },
            SessionEvent::TurnComplete,
            SessionEvent::Done,
            SessionEvent::Cancelled,
            SessionEvent::Error {
                message: "Upstream timeout".into(),
            },
        ];

        for ev in samples {
            let json = serde_json::to_value(&ev).expect("serialize SessionEvent");
            assert!(json.get("type").and_then(|v| v.as_str()).is_some());
            let round_trip: SessionEvent =
                serde_json::from_value(json).expect("deserialize SessionEvent");
            assert_eq!(round_trip, ev);
        }

        // Verify optional `None` fields are omitted instead of serialized as `null`.
        let ask = serde_json::to_value(SessionEvent::AskQuestion {
            request_id: "ask_1".into(),
            question: "Pick".into(),
            options: vec![],
            subagent_session_id: None,
        })
        .expect("serialize ask");
        assert!(ask.get("subagent_session_id").is_none());
    }

    #[test]
    fn storage_changed_event_serializes_lowercase_scopes() {
        let ev = StorageChangedEvent {
            paths: vec!["~/.operon/config/config.json".into()],
            scopes: vec![StorageScope::Config, StorageScope::Index],
        };
        let val = serde_json::to_value(&ev).expect("serialize StorageChangedEvent");
        assert_eq!(val["scopes"], serde_json::json!(["config", "index"]));
    }
}
