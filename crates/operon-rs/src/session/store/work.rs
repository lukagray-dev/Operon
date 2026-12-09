//! Persistence for `sessions/work/<wrk-id>/` (Desktop/VS Code/Chrome/Mobile) and `sessions/connectors/<connector-id>/<chn-id>/`.
//!
//! What this file does:
//! - Reads/writes `<session-id>.json`, `PLAN.md`, and `SUMMARY.md` inside each session bundle directory.
//! - Updates `index.json` atomically on session creation, turn completion, rename, pin, or archive.
