//! Canonical `SessionEvent` and `SessionCommand` types for the agent loop.
//!
//! What this file does:
//! - Outbound `SessionEvent`: `SessionStarted`, `TextDelta`, `ThinkingDelta`, `WorkSpanTick`,
//!   `ToolCallStart`, `ToolCallArgsReady`, `ToolProgress`, `ToolCallResult`, `ApprovalRequired`,
//!   `OutOfBoundsDirPrompt`, `AskQuestion`, `SubagentSpawned/Progress/Completed/Failed`,
//!   `CompactionStarted/Occurred`, `TokenUsageUpdated`, `StorageChanged`, `TurnComplete`, `Done`, `Error`.
//! - Inbound `SessionCommand`: `Approve`, `Deny`, `AllowDirectoryOnce`, `AllowAndAddDirectory`,
//!   `AskResponse`, and `Cancel`.
//!
//! How it connects:
//! - Imported by `session::runner` (to emit events and await user decisions) and `operon-bridge`.
