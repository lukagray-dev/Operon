//! Unit tests for `memory_search`.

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
        let root = std::env::temp_dir().join(format!("operon-ms-{label}-{}", Uuid::new_v4()));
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

#[test]
fn searches_memory_markdown_case_insensitively_by_default() {
    let env = TempMem::new("search");
    fs::write(
        env.1.memory_dir().join("project.md"),
        "Prefers Rust and Tauri v2.\n",
    )
    .unwrap();
    fs::write(
        env.1.workspace_dir().join("leak.md"),
        "Prefers Rust outside memory.\n",
    )
    .unwrap();

    let args = parse_args(&json!({ "pattern": "tauri" })).unwrap();
    let res = execute(&env.1, &args);
    assert!(!res.is_error);
    assert!(res.content.contains("project.md (1 match)"));
    assert!(!res.content.contains("leak.md"));
}
