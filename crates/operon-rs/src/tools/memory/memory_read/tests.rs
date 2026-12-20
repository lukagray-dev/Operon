//! Unit tests for `memory_read`.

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
        let root = std::env::temp_dir().join(format!("operon-mr-{label}-{}", Uuid::new_v4()));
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
async fn reads_memory_file_with_typed_ranges_line_numbers_and_blocks_traversal() {
    let env = TempMem::new("read");
    fs::write(env.1.memory_dir().join("notes.md"), "line1\nline2\nline3\n").unwrap();

    assert!(parse_args(&json!({ "paths": ["notes.md"] })).is_err());
    assert!(parse_args(&json!({ "file": "notes.md", "start_line": 0 })).is_err());
    assert!(parse_args(&json!({ "file": "notes.md", "start_line": 3, "end_line": 1 })).is_err());

    let ok_args = parse_args(&json!({
        "file": "notes.md",
        "start_line": 2,
        "end_line": 3
    }))
    .unwrap();
    let ok = execute(&env.1, &env.2, &ok_args).await;
    assert!(!ok.is_error);
    assert!(
        ok.content
            .contains("=== notes.md | Line 2 to 3 ===\nL2: line2\nL3: line3")
    );

    let full_args = parse_args(&json!({ "file": "SOUL.md" })).unwrap();
    let full = execute(&env.1, &env.2, &full_args).await;
    assert!(!full.is_error);
    assert!(full.content.contains("=== SOUL.md | Line 1 to"));
    assert!(full.content.contains("L1: "));

    let bad_args = parse_args(&json!({ "file": "../config/profile.json" })).unwrap();
    let bad = execute(&env.1, &env.2, &bad_args).await;
    assert!(bad.is_error);
    assert!(
        bad.content
            .contains("=== ERROR: Memory Read Failed (memory_read) ===")
    );
}
