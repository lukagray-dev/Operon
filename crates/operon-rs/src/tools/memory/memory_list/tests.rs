//! Unit tests for `memory_list`.

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use uuid::Uuid;

use crate::config::{OperonPaths, bootstrap_operon_dir};

use super::args::parse_args;
use super::executor::execute;

struct TempMem(PathBuf, OperonPaths);
impl TempMem {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-ml-{label}-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(&root);
        bootstrap_operon_dir(&paths).unwrap();
        Self(root, paths)
    }
}
impl Drop for TempMem {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn lists_seeded_and_topic_memory_files() {
    let env = TempMem::new("list");
    parse_args(&json!({})).unwrap();
    fs::write(env.1.memory_dir().join("rust-notes.md"), "# Notes\n").unwrap();

    let res = execute(&env.1).await;
    assert!(!res.is_error);
    assert!(res.content.contains("=== Memory Files (3 items) ==="));
    assert!(res.content.contains("[FILE] SOUL.md #"));
    assert!(res.content.contains("[FILE] MEMORY.md #"));
    assert!(res.content.contains("[FILE] rust-notes.md #"));
}
