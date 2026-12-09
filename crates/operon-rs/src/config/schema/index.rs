//! Schema for `~/.operon/index.json` (lightweight global session manifest for `< 2ms` sidebar load & sync).
//!
//! What this file does:
//! - Tracks `id` (`res_`/`wrk_`/`chn_`), `mode`, `connector_id`, `title`, `host`, `workspace_dir`,
//!   timestamps, `message_count`, `pinned`, `archived`, and `content_hash` (`sha256:...`).
//! - Provides deterministic SHA-256 `content_hash` formatting (`sha256:<lowercase hex>`).
//!
//! How it connects:
//! - Updated atomically by `session::store` on create/turn/rollback/fork/delete and diffed by `sync::drive`.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Current schema version for `index.json`.
pub const INDEX_SCHEMA_VERSION: u32 = 1;

/// Active operational mode inside Operon (`Work` agent vs grounded `AI Research`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionMode {
    /// Autonomous Work / Connector execution mode (`wrk_` or `chn_`).
    Work,
    /// Grounded AI Research mode (`res_`).
    Research,
}

/// Originating UI shell hosting the shared frontend (`null` for connector/cron sessions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostKind {
    /// Android / iOS Tauri shell.
    Mobile,
    /// Windows / macOS / Linux Tauri desktop shell.
    Desktop,
    /// VS Code Webview extension host.
    #[serde(rename = "vscode")]
    VsCode,
    /// Chrome / Edge MV3 Side Panel extension.
    Chrome,
}

/// Lightweight session manifest entry stored in `~/.operon/index.json`.
///
/// Matches `SessionSummary` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSummary {
    /// Session identifier (`res_<ULID>`, `wrk_<ULID>`, or `chn_<ULID>`).
    pub id: String,
    /// Session execution mode (`"research"` or `"work"`).
    pub mode: SessionMode,
    /// Originating MCP connector server ID if this is a `chn_` session, otherwise `null`.
    pub connector_id: Option<String>,
    /// Human-readable session title shown in the sidebar.
    pub title: String,
    /// Originating UI surface (`null` for connector/cron sessions).
    pub host: Option<HostKind>,
    /// Associated workspace directory (`null` for research or unassigned work sessions).
    pub workspace_dir: Option<String>,
    /// ISO-8601 UTC creation timestamp.
    pub created_at: String,
    /// ISO-8601 UTC last-updated timestamp.
    pub updated_at: String,
    /// Number of user + assistant messages in the transcript.
    pub message_count: usize,
    /// Whether pinned to the top of the sidebar.
    pub pinned: bool,
    /// Whether archived from the active sidebar list.
    pub archived: bool,
    /// Content digest (`sha256:<hex>`) of the canonical `<session-id>.json` payload.
    pub content_hash: String,
}

/// Root `~/.operon/index.json` manifest structure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexManifest {
    /// Schema version (`1`).
    pub version: u32,
    /// ISO-8601 UTC timestamp of the last manifest mutation.
    pub updated_at: String,
    /// Ordered list of session summary records.
    pub sessions: Vec<SessionSummary>,
}

impl Default for IndexManifest {
    fn default() -> Self {
        Self {
            version: INDEX_SCHEMA_VERSION,
            updated_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            sessions: Vec::new(),
        }
    }
}

/// Computes `sha256:<lowercase_hex>` for a session bundle or config payload.
#[must_use]
pub fn compute_content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(7 + digest.len() * 2);
    hex.push_str("sha256:");
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_manifest_defaults_and_roundtrips_cleanly() {
        let mut manifest = IndexManifest::default();
        assert_eq!(manifest.version, 1);
        manifest.sessions.push(SessionSummary {
            id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0".into(),
            mode: SessionMode::Work,
            connector_id: None,
            title: "Build core".into(),
            host: Some(HostKind::VsCode),
            workspace_dir: Some("D:\\Operon".into()),
            created_at: "2026-12-01T16:00:00Z".into(),
            updated_at: "2026-12-01T16:30:00Z".into(),
            message_count: 2,
            pinned: true,
            archived: false,
            content_hash: compute_content_hash(b"hello"),
        });

        let json = serde_json::to_value(&manifest).expect("serialize");
        assert_eq!(json["sessions"][0]["host"], "vscode");
        assert_eq!(json["sessions"][0]["mode"], "work");
        assert!(
            json["sessions"][0]["content_hash"]
                .as_str()
                .expect("hash")
                .starts_with("sha256:")
        );

        let parsed: IndexManifest = serde_json::from_value(json).expect("deserialize");
        assert_eq!(parsed, manifest);
    }
}
