//! Human-in-the-loop approval suspension and routing for active UI and connector sessions.
//!
//! What this file does:
//! - OOB directory prompt (Step 2): `Allow & Add to Allowlist` (persists to `permissions.json`),
//!   `Allow Once` (single call, uncached), or `Deny`.
//! - Per-tool `ask` prompt (Step 4): routes to active Desktop/VS Code/Chrome/Mobile UI surface
//!   (or remote Mobile Cockpit when triggered from a background connector session) with a timeout.
//!
//! How it connects:
//! - Emits `ApprovalRequired` / `OutOfBoundsDirPrompt` via `events`, awaits `SessionCommand` in `session::runner`,
//!   and updates `permissions.json` via `config::loader::persistence` when permanently allowlisted.
