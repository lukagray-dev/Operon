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
async fn supports_safe_create_default_overwrite_append_and_blocks_traversal() {
    let env = TempMem::new("write");
    assert!(parse_args(&json!({ "operations": [] })).is_err());
    assert!(
        parse_args(&json!({
            "file": "MEMORY.md",
            "content": "oops",
            "overwrite": true,
            "append": true
        }))
        .is_err()
    );

    let create_topic = parse_args(&json!({
        "file": "topic-a.md",
        "content": "# Topic A\n"
    }))
    .unwrap();
    let res1 = execute(&env.1, &env.2, &create_topic).await;
    assert!(!res1.is_error);
    assert!(res1.content.contains("=== Wrote 1 memory file(s) ==="));

    // Safe create refuses to overwrite existing file.
    let collide = execute(&env.1, &env.2, &create_topic).await;
    assert!(collide.is_error);
    assert!(collide.content.contains("overwrite=true"));
    assert!(collide.content.contains("append=true"));

    // Append under lock adds cleanly.
    let append_args = parse_args(&json!({
        "file": "MEMORY.md",
        "content": "- Likes Rust\n",
        "append": true
    }))
    .unwrap();
    let app_res = execute(&env.1, &env.2, &append_args).await;
    assert!(!app_res.is_error);
    assert!(
        fs::read_to_string(env.1.memory_md())
            .unwrap()
            .contains("- Likes Rust")
    );

    // Overwrite replaces cleanly.
    let ow_args = parse_args(&json!({
        "file": "topic-a.md",
        "content": "# Replaced\n",
        "overwrite": true
    }))
    .unwrap();
    let ow_res = execute(&env.1, &env.2, &ow_args).await;
    assert!(!ow_res.is_error);
    assert_eq!(
        fs::read_to_string(env.1.memory_dir().join("topic-a.md")).unwrap(),
        "# Replaced\n"
    );

    // Traversal blocked.
    let bad = parse_args(&json!({ "file": "../escape.md", "content": "nope" })).unwrap();
    let bad_res = execute(&env.1, &env.2, &bad).await;
    assert!(bad_res.is_error);
}
