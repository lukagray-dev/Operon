//! Unit tests for `edit_file`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use uuid::Uuid;

use crate::config::atomic::PathLockRegistry;
use crate::config::{OperonPaths, bootstrap_operon_dir};
use crate::tools::dispatcher::ReadLedger;

use super::args::parse_args;
use super::executor::execute;

struct TempWs(PathBuf, OperonPaths, PathBuf, Arc<PathLockRegistry>);
impl TempWs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-ef-{label}-{}", Uuid::new_v4()));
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
async fn enforces_read_ledger_and_commits_partial_hunks_atomically() {
    let env = TempWs::new("edit");
    let target = env.2.join("src/lib.rs");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, "fn alpha() {}\nfn beta() {}\n").unwrap();

    let args = parse_args(&json!({
        "operations": [{
            "path": "src/lib.rs",
            "edits": [
                { "old_string": "fn alpha() {}", "new_string": "fn alpha() -> i32 { 1 }" },
                { "old_string": "fn missing() {}", "new_string": "fn nope() {}" }
            ]
        }]
    }))
    .unwrap();

    // Unread file must be blocked by ReadLedger.
    let mut ledger = ReadLedger::new();
    let blocked = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &args,
        &ledger,
    )
    .await;
    assert!(blocked.is_error);
    assert!(
        blocked
            .content
            .contains("has not been read in the active context window")
    );
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "fn alpha() {}\nfn beta() {}\n"
    );

    // After reading, hunk 1 commits atomically while hunk 2 reports structured failure.
    ledger.record_read(fs::canonicalize(&target).unwrap(), None);
    let partial = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &args,
        &ledger,
    )
    .await;
    assert!(partial.is_error);
    // A failed hunk must not erase the change that reached disk.
    assert_eq!(partial.file_outcomes[0].status, "partial");
    assert!(partial.file_outcomes[0].before.is_some());
    assert!(partial.file_outcomes[0].after.is_some());
    assert!(partial.content.contains("Hunk 1"));
    assert!(partial.content.contains("[FAILED] Hunk 2"));
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "fn alpha() -> i32 { 1 }\nfn beta() {}\n"
    );
}
