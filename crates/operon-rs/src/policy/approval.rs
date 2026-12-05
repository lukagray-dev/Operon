//! Human-in-the-loop approval suspension and routing for Owner and Guest sessions.
//!
//! What this file does:
//! - Owner OOB directory prompt (Step 2): `Allow & Add to Allowlist` (persists to `permissions.json`),
//!   `Allow Once` (single call, uncached), or `Deny`.
//! - Per-tool `ask` prompt (Step 4): routes to active surface for Owner, or escalates Guest channel
//!   requests to Desktop/Mobile Remote Cockpit with a 5-minute auto-deny timeout.
//!
//! How it connects:
//! - Emits `ApprovalRequired` / `OutOfBoundsDirPrompt` via `events`, awaits `SessionCommand` in `session::runner`,
//!   and updates `permissions.json` via `config::loader::persistence` when permanently allowlisted.
