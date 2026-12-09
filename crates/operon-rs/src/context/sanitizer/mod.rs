//! Pure pre-flight message sanitizer (zero I/O) run before every LLM request.
//!
//! How it connects:
//! - Called by `session::runner::loop_impl` on `messages[active_from_message_index..]`
//!   before `context::normalize`.

pub mod integrity;
pub mod orphans;
pub mod timestamp;

use crate::context::types::SessionMessage;
use crate::providers::Provider;

/// Runs the complete pre-flight sanitization pipeline over an active message slice:
/// 1. Prunes orphaned `ToolUse` / `ToolResult` blocks (`orphans::drop_orphan_tool_blocks`).
/// 2. Strips UI-only metadata, foreign `provider_meta` signatures, duplicate tool IDs,
///    and enforces turn integrity (`integrity::clean_messages_for_wire`).
#[must_use]
pub fn sanitize_for_provider(
    messages: &[SessionMessage],
    active_provider: Provider,
) -> Vec<SessionMessage> {
    let without_orphans = orphans::drop_orphan_tool_blocks(messages);
    integrity::clean_messages_for_wire(&without_orphans, active_provider)
}
