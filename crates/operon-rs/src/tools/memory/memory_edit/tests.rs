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
async fn edits_memory_file_with_fuzzy_fallback() {
    let env = TempMem::new("edit");
    fs::write(
        env.1.memory_dir().join("notes.md"),
        "# Notes\n- User prefers light theme   \n",
    )
    .unwrap();

    let args = parse_args(&json!({
        "operations": [{
            "file": "notes.md",
            "edits": [{
                "old_string": "- User prefers light theme",
                "new_string": "- User prefers dark theme"
            }]
        }]
    }))
    .unwrap();

    let res = execute(&env.1, &env.2, &args).await;
    assert!(!res.is_error);
    assert!(res.content.contains("=== Edited 1 memory file(s) ==="));
    assert!(
        fs::read_to_string(env.1.memory_dir().join("notes.md"))
            .unwrap()
            .contains("- User prefers dark theme")
    );
}
