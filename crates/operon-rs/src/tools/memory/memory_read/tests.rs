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
async fn reads_memory_files_with_ranges_and_blocks_traversal() {
    let env = TempMem::new("read");
    fs::write(env.1.memory_dir().join("notes.md"), "line1\nline2\nline3\n").unwrap();

    let ok_args = parse_args(&json!({ "paths": ["notes.md#2-3", "SOUL.md"] })).unwrap();
    let ok = execute(&env.1, &env.2, &ok_args).await;
    assert!(!ok.is_error);
    assert!(
        ok.content
            .contains("=== notes.md | Line 2 to 3 ===\nline2\nline3")
    );
    assert!(ok.content.contains("=== SOUL.md | Line 1 to"));

    let bad_args = parse_args(&json!({ "paths": ["../config/profile.json"] })).unwrap();
    let bad = execute(&env.1, &env.2, &bad_args).await;
    assert!(bad.is_error);
    assert!(
        bad.content
            .contains("=== ERROR: Memory Read Failed (memory_read) ===")
    );
}
