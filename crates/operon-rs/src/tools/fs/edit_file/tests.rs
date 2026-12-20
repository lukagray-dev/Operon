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
async fn enforces_read_ledger_and_applies_multi_hunk_edits_atomically() {
    let env = TempWs::new("edit");
    let target = env.2.join("src/lib.rs");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, "fn alpha() {}\nfn beta() {}\n").unwrap();

    assert!(parse_args(&json!({ "operations": [] })).is_err());

    let mixed_args = parse_args(&json!({
        "path": "src/lib.rs",
        "edits": [
            { "old_string": "fn alpha() {}", "new_string": "fn alpha() -> i32 { 1 }" },
            { "old_string": "fn missing() {}", "new_string": "fn nope() {}" }
        ]
    }))
    .unwrap();

    // Unread file must be blocked by ReadLedger.
    let mut ledger = ReadLedger::new();
    let blocked = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &mixed_args,
        &ledger,
    )
    .await;
    assert!(blocked.is_error);
    assert!(
        blocked
            .content
            .contains("has not been read in the active context window")
    );
    assert!(blocked.content.contains("read_file"));
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "fn alpha() {}\nfn beta() {}\n"
    );

    // After reading, if ANY hunk fails, disk MUST remain unmodified (true atomicity).
    ledger.record_read(fs::canonicalize(&target).unwrap(), None);
    let atomic_fail = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &mixed_args,
        &ledger,
    )
    .await;
    assert!(atomic_fail.is_error);
    assert_eq!(atomic_fail.file_outcomes[0].status, "failed");
    assert!(atomic_fail.file_outcomes[0].after.is_none());
    assert!(atomic_fail.content.contains("disk unmodified"));
    assert!(atomic_fail.content.contains("[ROLLED BACK] Hunk 1"));
    assert!(atomic_fail.content.contains("[FAILED] Hunk 2"));
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "fn alpha() {}\nfn beta() {}\n"
    );

    // When all hunks match (and exact case matches), all apply cleanly.
    let ok_args = parse_args(&json!({
        "path": "src/lib.rs",
        "edits": [
            { "old_string": "fn alpha() {}", "new_string": "fn alpha() -> i32 { 1 }" },
            { "old_string": "fn beta() {}", "new_string": "fn beta() -> i32 { 2 }" }
        ]
    }))
    .unwrap();
    let ok = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &ok_args,
        &ledger,
    )
    .await;
    assert!(!ok.is_error);
    assert_eq!(ok.file_outcomes[0].status, "ok");
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "fn alpha() -> i32 { 1 }\nfn beta() -> i32 { 2 }\n"
    );

    // Casing mismatch must NOT silently match in code edits.
    let case_args = parse_args(&json!({
        "path": "src/lib.rs",
        "edits": [
            { "old_string": "fn ALPHA() -> i32 { 1 }", "new_string": "fn wrong() {}" }
        ]
    }))
    .unwrap();
    let case_fail = execute(
        &env.1,
        &env.3,
        &env.0,
        Some(&env.2.to_string_lossy()),
        &case_args,
        &ledger,
    )
    .await;
    assert!(case_fail.is_error);
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "fn alpha() -> i32 { 1 }\nfn beta() -> i32 { 2 }\n"
    );
}
