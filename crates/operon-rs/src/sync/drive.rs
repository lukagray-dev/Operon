//! Google Drive `appDataFolder` bidirectional sync engine.
//!
//! What this file does:
//! - Syncs `index.json`, `config/*.json`, `memory/**`, and `sessions/**` (media <= 10 MB),
//!   excluding local-only `workspace/**` and `sessions/whatsapp/.auth/**`.
//! - Keys files by POSIX path + SHA-256 checksum; resolves conflicts via last-write-wins + `<file>.conflict-<ts>` backup.
//!
//! How it connects:
//! - Triggered on boot, sign-in, periodic background intervals, and after session turns via `config::atomic`.
