//! Unit tests for `memory_edit`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use uuid::Uuid;

use crate::config::atomic::PathLockRegistry;
use crate::config::{OperonPaths, bootstrap_operon_dir};

use super::args::parse_args;
use super::executor::execute;

struct TempMem(PathBuf, OperonPaths, Arc<PathLockRegistry>);
impl TempMem {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-me-{label}-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(&root);
        bootstrap_operon_dir(&paths).unwrap();
        Self(root, paths, Arc::new(PathLockRegistry::new()))
    }
}
impl Drop for TempMem {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn edits_memory_file_atomically_with_prose_fuzzy_fallback() {
    let env = TempMem::new("edit");
    let notes = env.1.memory_dir().join("notes.md");
    fs::write(&notes, "# Notes\n- User prefers light theme   \n").unwrap();

    assert!(parse_args(&json!({ "operations": [] })).is_err());

    // Partial failure MUST leave disk unmodified (atomic per file).
    let mixed = parse_args(&json!({
        "file": "notes.md",
        "edits": [
            { "old_string": "- User prefers light theme", "new_string": "- User prefers dark theme" },
            { "old_string": "- nonexistent bullet", "new_string": "- nope" }
        ]
    }))
    .unwrap();
    let fail_res = execute(&env.1, &env.2, &mixed).await;
    assert!(fail_res.is_error);
    assert!(fail_res.content.contains("disk unmodified"));
    assert!(fail_res.content.contains("[ROLLED BACK] Hunk 1"));
    assert!(
        fs::read_to_string(&notes)
            .unwrap()
            .contains("- User prefers light theme")
    );

    // Case-insensitive + rstrip fuzzy fallback still works for Markdown prose.
    let ok = parse_args(&json!({
        "file": "notes.md",
        "edits": [{
            "old_string": "- USER PREFERS LIGHT THEME",
            "new_string": "- User prefers dark theme"
        }]
    }))
    .unwrap();

    let res = execute(&env.1, &env.2, &ok).await;
    assert!(!res.is_error);
    assert!(res.content.contains("=== Edited 1 memory file(s) ==="));
    assert!(
        fs::read_to_string(&notes)
            .unwrap()
            .contains("- User prefers dark theme")
    );
}
