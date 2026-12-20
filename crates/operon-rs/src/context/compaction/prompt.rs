//! Fixed `=== COMPACTION INSTRUCTIONS ===` prompt defined in `docs/SYSTEM-PROMPT-AND-SESSIONS.md`.

/// Verbatim compaction summarization instructions sent when compacting a session
/// (either automatically at the configured threshold or manually via `/compact`).
pub const COMPACTION_INSTRUCTIONS: &str = "\
=== COMPACTION INSTRUCTIONS ===
You are compacting an ongoing Operon session to free up context window space. Summarize the conversation and execution history above into a dense, high-signal continuation checkpoint so the agent can seamlessly continue without losing critical state.

Include the following sections in your summary:
1. **Primary Goal & User Intent:** What the user is trying to accomplish overall.
2. **Completed Work & Verified Facts:** Files read, created, or modified (with exact paths and key symbols/findings), commands executed, and research conclusions verified so far.
3. **Active Plan & Current Progress:** Current state of `PLAN.md` and `todos`, including what is completed, in progress, or blocked.
4. **Key Decisions, Constraints & Errors:** Architectural choices made, user preferences/clarifications from `ask_question`, and errors encountered or resolved.
5. **Immediate Next Step:** What needs to happen next to continue cleanly.

Be exhaustive on file paths, identifiers, exact values, and technical decisions; omit conversational filler.";
