//! Unit tests for `run_command`.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;
use uuid::Uuid;

use crate::config::{OperonPaths, bootstrap_operon_dir};

use super::args::parse_args;
use super::executor::execute;
use super::output::{cap_command_output, merge_streams};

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
async fn runs_command_supports_cwd_powershell_quoting_and_stderr_separator() {
    let env = TempWs::new("cmd");
    let sub = env.2.join("sub");
    fs::create_dir_all(&sub).unwrap();

    // Non-zero exit works directly without double-wrapping `cmd /C`.
    let fail_args = parse_args(&json!({ "command": "exit 7" })).unwrap();
    let fail_res = execute(&env.1, Some(&env.2.to_string_lossy()), &fail_args).await;
    assert!(fail_res.is_error);
    assert!(fail_res.content.contains("exit code 7"));

    // Explicit `cwd` runs inside subdirectory and `stdout` + `stderr` show separator.
    #[cfg(windows)]
    let cmd_str = "Write-Output ((Get-Location).Path); 1..3 | ForEach-Object { \"item_$_\" }; [Console]::Error.WriteLine('err_line')";
    #[cfg(not(windows))]
    let cmd_str = "pwd; printf 'item_1\\nitem_2\\nitem_3\\n'; echo err_line >&2";

    let ok_args = parse_args(&json!({ "command": cmd_str, "cwd": "sub" })).unwrap();
    let ok_res = execute(&env.1, Some(&env.2.to_string_lossy()), &ok_args).await;
    assert!(!ok_res.is_error, "unexpected error: {}", ok_res.content);
    assert!(ok_res.content.contains("sub"));
    assert!(ok_res.content.contains("item_1"));
    assert!(ok_res.content.contains("item_3"));
    assert!(ok_res.content.contains("--- stderr ---"));
    assert!(ok_res.content.contains("err_line"));

    let merged = merge_streams("out\n", "err\n");
    assert_eq!(merged, "out\n--- stderr ---\nerr");
}

#[tokio::test]
async fn kills_timed_out_command_promptly_and_bounds_large_output() {
    let env = TempWs::new("timeout-cap");

    let sleep_cmd = if cfg!(windows) {
        "Start-Sleep -Seconds 30"
    } else {
        "sleep 30"
    };
    let timeout_args = parse_args(&json!({ "command": sleep_cmd, "timeout_secs": 1 })).unwrap();
    let started = Instant::now();
    let timeout_res = execute(&env.1, Some(&env.2.to_string_lossy()), &timeout_args).await;
    assert!(timeout_res.is_error);
    assert!(timeout_res.content.contains("Command Timed Out"));
    assert!(started.elapsed().as_secs() < 10);

    // Output far exceeding 10,000 chars preserves head, tail, and omission count.
    let huge = format!("START_SENTINEL{}\nEND_SENTINEL", "x".repeat(12_500));
    let capped = cap_command_output(&huge);
    assert!(capped.starts_with("START_SENTINEL"));
    assert!(capped.ends_with("END_SENTINEL"));
    assert!(capped.contains("[... omitted "));
    assert!(capped.contains("characters"));

    // Real subprocess generating >100 KB stays bounded cleanly.
    #[cfg(windows)]
    let noisy_cmd = "1..4000 | ForEach-Object { \"line_${_}:\" + ('a' * 30) }";
    #[cfg(not(windows))]
    let noisy_cmd = "i=1; while [ $i -le 4000 ]; do echo \"line_$i:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"; i=$((i+1)); done";
    let noisy_args = parse_args(&json!({ "command": noisy_cmd, "timeout_secs": 20 })).unwrap();
    let noisy_res = execute(&env.1, Some(&env.2.to_string_lossy()), &noisy_args).await;
    assert!(
        !noisy_res.is_error,
        "unexpected error: {}",
        noisy_res.content
    );
    assert!(noisy_res.content.contains("line_1:"));
    assert!(noisy_res.content.contains("line_4000:"));
    assert!(noisy_res.content.contains("omitted"));
}
