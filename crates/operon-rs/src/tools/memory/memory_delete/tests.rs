//! Unit tests for `memory_delete`.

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
        let root = std::env::temp_dir().join(format!("operon-md-{label}-{}", Uuid::new_v4()));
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
async fn deletes_topic_files_and_protects_core_memory_files() {
    let env = TempMem::new("delete");
    let topic = env.1.memory_dir().join("old-notes.md");
    fs::write(&topic, "obsolete").unwrap();

    let del_topic = parse_args(&json!({ "file": "old-notes.md" })).unwrap();
    let res = execute(&env.1, &env.2, &del_topic).await;
    assert!(!res.is_error);
    assert_eq!(res.content, "=== Deleted memory/old-notes.md ===");
    assert!(!topic.exists());

    for protected in ["SOUL.md", "MEMORY.md"] {
        let args = parse_args(&json!({ "file": protected })).unwrap();
        let blocked = execute(&env.1, &env.2, &args).await;
        assert!(blocked.is_error);
        assert!(
            blocked
                .content
                .contains("=== ERROR: Protected File (memory_delete) ===")
        );
    }
}
