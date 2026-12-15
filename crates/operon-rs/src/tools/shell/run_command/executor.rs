//! Non-interactive stateless subprocess executor for `run_command`.
//!
//! Sets `CI=true`, `GIT_TERMINAL_PROMPT=0`, and `NO_COLOR=1`, enforces `1..=300s` timeouts
//! with clean child process termination, and caps output at 10,000 characters.

use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::config::paths::OperonPaths;

use super::args::RunCommandArgs;
use super::error::format_command_error;
use super::output::{cap_command_output, format_command_result};

/// Outcome of executing `run_command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommandExecution {
    /// Raw-text status header and output (never empty).
    pub content: String,
    /// `true` on non-zero exit code, timeout, or spawn failure.
    pub is_error: bool,
}

/// Executes `args.command` inside `workspace_dir` (falling back to `~/.operon/workspace/`).
pub async fn execute(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    args: &RunCommandArgs,
) -> RunCommandExecution {
    let cwd = match resolve_command_cwd(paths, workspace_dir) {
        Ok(dir) => dir,
        Err(msg) => {
            return RunCommandExecution {
                content: format_command_error(
                    "Invalid Working Directory",
                    &msg,
                    "Command was not started.",
                    "Verify the session workspace_dir exists on disk.",
                ),
                is_error: true,
            };
        }
    };

    let started = Instant::now();
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", &args.command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", &args.command]);
        c
    };

    cmd.current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("CI", "true")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("NO_COLOR", "1")
        .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            return RunCommandExecution {
                content: format_command_error(
                    "Spawn Failed",
                    &format!("Failed to launch command: {err}"),
                    &format!("cwd='{}'", cwd.display()),
                    "Verify the shell binary and executable exist on PATH.",
                ),
                is_error: true,
            };
        }
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let wait_res = tokio::time::timeout(Duration::from_secs(args.timeout_secs), child.wait()).await;

    match wait_res {
        Ok(Ok(status)) => {
            let out_str = stdout_task.await.unwrap_or_default();
            let err_str = stderr_task.await.unwrap_or_default();
            let merged = merge_streams(&out_str, &err_str);
            let exit_code = status.code().unwrap_or(-1);
            let duration_ms = started.elapsed().as_millis() as u64;
            RunCommandExecution {
                content: format_command_result(exit_code, duration_ms, &cwd, &merged),
                is_error: exit_code != 0,
            }
        }
        Ok(Err(err)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            RunCommandExecution {
                content: format_command_error(
                    "Wait Failed",
                    &format!("Failed waiting for subprocess: {err}"),
                    &format!("cwd='{}'", cwd.display()),
                    "Retry with a simpler command.",
                ),
                is_error: true,
            }
        }
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            let out_str = stdout_task.await.unwrap_or_default();
            let err_str = stderr_task.await.unwrap_or_default();
            let partial = merge_streams(&out_str, &err_str);
            let partial_note = if partial.trim().is_empty() {
                String::new()
            } else {
                format!(
                    "\nPartial output before timeout:\n{}",
                    cap_command_output(partial.trim())
                )
            };
            RunCommandExecution {
                content: format_command_error(
                    "Command Timed Out",
                    &format!(
                        "Command exceeded timeout of {}s and was terminated.{partial_note}",
                        args.timeout_secs
                    ),
                    &format!("cwd='{}' | command='{}'", cwd.display(), args.command),
                    "Split long commands into smaller steps, pass non-interactive flags (`-y`, `--no-pager`), or increase `timeout_secs` up to 300.",
                ),
                is_error: true,
            }
        }
    }
}

fn resolve_command_cwd(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
) -> Result<PathBuf, String> {
    let raw = workspace_dir.map(str::trim).filter(|s| !s.is_empty());
    let dir = match raw {
        Some(ws) => paths.expand_tilde(ws).map_err(|e| e.to_string())?,
        None => paths.workspace_dir(),
    };
    if raw.is_none() {
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create default workspace: {e}"))?;
    }
    if !dir.is_dir() {
        return Err(format!(
            "working directory '{}' does not exist or is not a directory",
            dir.display()
        ));
    }
    Ok(dir)
}

fn merge_streams(stdout: &str, stderr: &str) -> String {
    match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => stdout.to_string(),
        (true, false) => stderr.to_string(),
        (false, false) => format!("{stdout}\n{stderr}"),
    }
}
