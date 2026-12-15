//! Unit tests for `memory_write`.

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
        let root = std::env::temp_dir().join(format!("operon-mw-{label}-{}", Uuid::new_v4()));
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
async fn appends_and_creates_memory_files_while_blocking_traversal() {
    let env = TempMem::new("write");
    let args = parse_args(&json!({
        "operations": [
            { "file": "MEMORY.md", "mode": "append", "content": "- Likes Rust\n" },
            { "file": "topic-a.md", "mode": "create", "content": "# Topic A\n" }
        ]
    }))
    .unwrap();

    let res = execute(&env.1, &env.2, &args).await;
    assert!(!res.is_error);
    assert!(res.content.contains("=== Wrote 2 memory file(s) ==="));
    assert!(
        fs::read_to_string(env.1.memory_md())
            .unwrap()
            .contains("- Likes Rust")
    );

    let bad = parse_args(&json!({
        "operations": [{ "file": "../escape.md", "mode": "create", "content": "nope" }]
    }))
    .unwrap();
    let bad_res = execute(&env.1, &env.2, &bad).await;
    assert!(bad_res.is_error);
}
