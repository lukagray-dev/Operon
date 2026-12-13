//! Unit tests for `run_command`.

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use uuid::Uuid;

use crate::config::{OperonPaths, bootstrap_operon_dir};

use super::args::parse_args;
use super::executor::execute;
use super::output::cap_command_output;

struct TempWs(PathBuf, OperonPaths, PathBuf);
impl TempWs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-sh-{label}-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(root.join("dot-operon"));
        bootstrap_operon_dir(&paths).unwrap();
        let ws = paths.workspace_dir();
        Self(root, paths, ws)
    }
}
impl Drop for TempWs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn runs_command_with_ci_env_handles_nonzero_exit_and_caps_output() {
    let env = TempWs::new("cmd");
    let ok_args = parse_args(&json!({ "command": "echo hello_operon" })).unwrap();
    let ok_res = execute(&env.1, Some(&env.2.to_string_lossy()), &ok_args).await;
    assert!(!ok_res.is_error);
    assert!(ok_res.content.contains("exit"));
    assert!(ok_res.content.contains("hello_operon"));

    let fail_cmd = if cfg!(windows) {
        "cmd /C exit 7"
    } else {
        "exit 7"
    };
    let fail_args = parse_args(&json!({ "command": fail_cmd })).unwrap();
    let fail_res = execute(&env.1, Some(&env.2.to_string_lossy()), &fail_args).await;
    assert!(fail_res.is_error);
    assert!(fail_res.content.contains("exit code 7"));

    let huge = "a".repeat(12_500);
    let capped = cap_command_output(&huge);
    assert!(capped.contains("[... output truncated at 10000 characters ...]"));
}
