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
async fn supports_safe_create_default_overwrite_append_and_rejects_conflicting_flags() {
    let env = TempWs::new("write");
    assert!(
        parse_args(&json!({
            "path": "src/user.rs",
            "content": "oops",
            "overwrite": true,
            "append": true
        }))
        .is_err()
    );
    assert!(parse_args(&json!({ "operations": [] })).is_err());

    let create_args = parse_args(&json!({
        "path": "src/user.rs",
        "content": "pub struct User;"
    }))
    .unwrap();
    let res1 = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &create_args,
    )
    .await;
    assert!(!res1.is_error);
    assert!(res1.content.contains("created: 1 lines"));

    let append_args = parse_args(&json!({
        "path": "src/user.rs",
        "content": "pub struct Role;",
        "append": true
    }))
    .unwrap();
    let res2 = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &append_args,
    )
    .await;
    assert!(!res2.is_error);
    assert_eq!(res1.file_outcomes[0].after, res2.file_outcomes[0].before);
    assert_eq!(
        fs::read_to_string(env.2.join("src/user.rs")).unwrap(),
        "pub struct User;\npub struct Role;"
    );

    // Default create on existing file fails safely without modifying disk.
    let collide_res = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &create_args,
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
    assert!(collide_res.content.contains("overwrite=true"));
    assert_eq!(
        fs::read_to_string(env.2.join("src/user.rs")).unwrap(),
        "pub struct User;\npub struct Role;"
    );

    // Explicit overwrite=true replaces existing file cleanly.
    let overwrite_args = parse_args(&json!({
        "path": "src/user.rs",
        "content": "pub struct Account;\n",
        "overwrite": true
    }))
    .unwrap();
    let ow_res = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &overwrite_args,
    )
    .await;
    assert!(!ow_res.is_error);
    assert!(ow_res.content.contains("overwritten: 1 lines"));
    assert_eq!(
        fs::read_to_string(env.2.join("src/user.rs")).unwrap(),
        "pub struct Account;\n"
    );
}
