//! Unit tests for `write_file`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use uuid::Uuid;

use crate::config::atomic::PathLockRegistry;
use crate::config::{OperonPaths, bootstrap_operon_dir};

use super::args::parse_args;
use super::executor::execute;

struct TempWs(PathBuf, OperonPaths, PathBuf, Arc<PathLockRegistry>);
impl TempWs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-wf-{label}-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(root.join("dot-operon"));
        bootstrap_operon_dir(&paths).unwrap();
        let ws = paths.workspace_dir();
        Self(root, paths, ws, Arc::new(PathLockRegistry::new()))
    }
}
impl Drop for TempWs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn supports_create_overwrite_append_and_create_collision_recovery() {
    let env = TempWs::new("write");
    let args = parse_args(&json!({
        "operations": [
            { "path": "src/user.rs", "mode": "create", "content": "pub struct User;" },
            { "path": "src/user.rs", "mode": "append", "content": "pub struct Role;" }
        ]
    }))
    .unwrap();

    let res = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &args,
    )
    .await;
    assert!(!res.is_error);
    // An append starts at the exact content produced by the previous create.
    assert_eq!(res.file_outcomes[0].after, res.file_outcomes[1].before);
    assert!(res.file_outcomes[1].after.is_some());
    assert!(res.content.contains("Applied 2 of 2 write operation(s)"));
    assert_eq!(
        fs::read_to_string(env.2.join("src/user.rs")).unwrap(),
        "pub struct User;\npub struct Role;"
    );

    // `create` on existing file fails cleanly without overwriting.
    let collide = parse_args(&json!({
        "operations": [
            { "path": "src/user.rs", "mode": "create", "content": "oops" }
        ]
    }))
    .unwrap();
    let collide_res = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &collide,
    )
    .await;
    assert!(collide_res.is_error);
    assert_eq!(collide_res.file_outcomes[0].status, "failed");
    assert!(collide_res.file_outcomes[0].after.is_none());
    assert!(
        collide_res
            .content
            .contains("File already exists (2 lines)")
    );
    assert_eq!(
        fs::read_to_string(env.2.join("src/user.rs")).unwrap(),
        "pub struct User;\npub struct Role;"
    );
}
