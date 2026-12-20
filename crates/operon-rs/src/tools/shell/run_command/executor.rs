//! Non-interactive stateless subprocess executor for `run_command`.
//!
//! Uses PowerShell (`pwsh` if available, else `powershell.exe`) on Windows and `sh -c` on Unix.
//! Sets `CI=true`, `GIT_TERMINAL_PROMPT=0`, and `NO_COLOR=1`, enforces `1..=300s` timeouts
//! with full process-tree termination and bounded pipe draining, and caps buffered output
//! in memory so noisy commands cannot OOM the runtime.

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;

use super::args::RunCommandArgs;
use super::error::format_command_error;
use super::output::{MAX_COMMAND_OUTPUT_CHARS, cap_command_output, format_command_result, merge_streams};

/// Bytes kept per end (head & tail) of each stream before dropping middle bytes while draining.
/// Large enough for UTF-8 safety (> 5,000 chars) while bounding RAM strictly.
const STREAM_CAP_BYTES_PER_END: usize = MAX_COMMAND_OUTPUT_CHARS * 2;
/// Maximum time spent draining stdout/stderr after killing a timed-out process tree.
const POST_KILL_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

/// Outcome of executing `run_command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommandExecution {
    /// Raw-text status header and output (never empty).
    pub content: String,
    /// `true` on non-zero exit code, timeout, or spawn failure.
    pub is_error: bool,
}

/// Executes `args.command` inside `args.cwd` or `workspace_dir` (falling back to `~/.operon/workspace/`).
pub async fn execute(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    args: &RunCommandArgs,
) -> RunCommandExecution {
    let cwd = match resolve_command_cwd(paths, workspace_dir, args.cwd.as_deref()) {
        Ok(dir) => dir,
        Err(msg) => {
            return RunCommandExecution {
                content: format_command_error(
                    "Invalid Working Directory",
                    &msg,
                    "Command was not started.",
                    "Verify `cwd` / session workspace_dir exists and is a directory.",
                ),
                is_error: true,
            };
        }
    };

    let started = Instant::now();
    let mut cmd = build_shell_command(&args.command);
    cmd.current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("CI", "true")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("NO_COLOR", "1")
        .kill_on_drop(true);

    #[cfg(unix)]
    {
        // Isolate the shell in its own process group so timeouts can kill grandchildren too.
        cmd.process_group(0);
    }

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

    let pid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_task = tokio::spawn(async move {
        match stdout_pipe {
            Some(r) => read_stream_bounded(r).await,
            None => String::new(),
        }
    });
    let stderr_task = tokio::spawn(async move {
        match stderr_pipe {
            Some(r) => read_stream_bounded(r).await,
            None => String::new(),
        }
    });

    let wait_res = tokio::time::timeout(Duration::from_secs(args.timeout_secs), child.wait()).await;

    match wait_res {
        Ok(Ok(status)) => {
            let out_str = drain_task_bounded(stdout_task).await;
            let err_str = drain_task_bounded(stderr_task).await;
            let merged = merge_streams(&out_str, &err_str);
            let exit_code = status.code().unwrap_or(-1);
            let duration_ms = started.elapsed().as_millis() as u64;
            RunCommandExecution {
                content: format_command_result(exit_code, duration_ms, &cwd, &merged),
                is_error: exit_code != 0,
            }
        }
        Ok(Err(err)) => {
            terminate_process_tree(&mut child, pid).await;
            let _ = drain_task_bounded(stdout_task).await;
            let _ = drain_task_bounded(stderr_task).await;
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
            terminate_process_tree(&mut child, pid).await;
            let out_str = drain_task_bounded(stdout_task).await;
            let err_str = drain_task_bounded(stderr_task).await;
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

fn build_shell_command(command: &str) -> Command {
    #[cfg(windows)]
    {
        let shell = if super::args::has_pwsh_on_path() {
            "pwsh"
        } else {
            "powershell.exe"
        };
        let mut c = Command::new(shell);
        c.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            command,
        ]);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    }
}

async fn terminate_process_tree(child: &mut Child, pid: Option<u32>) {
    if let Some(pid) = pid {
        #[cfg(windows)]
        {
            let _ = tokio::time::timeout(
                Duration::from_secs(3),
                Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &pid.to_string()])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status(),
            )
            .await;
        }
        #[cfg(unix)]
        {
            let pgid_arg = format!("-{pid}");
            let _ = tokio::time::timeout(
                Duration::from_secs(3),
                Command::new("kill")
                    .args(["-KILL", "--", &pgid_arg])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status(),
            )
            .await;
        }
    }
    let _ = child.kill().await;
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
}

async fn drain_task_bounded(mut task: JoinHandle<String>) -> String {
    match tokio::time::timeout(POST_KILL_DRAIN_TIMEOUT, &mut task).await {
        Ok(Ok(s)) => s,
        Ok(Err(_)) => String::new(),
        Err(_) => {
            task.abort();
            String::new()
        }
    }
}

/// Reads an async stream while bounding RAM to `2 * STREAM_CAP_BYTES_PER_END` (head + tail).
/// Continues draining middle bytes until EOF so chatty subprocesses do not block or crash on SIGPIPE.
async fn read_stream_bounded<R: AsyncRead + Unpin>(mut reader: R) -> String {
    let mut head = Vec::new();
    let mut tail: VecDeque<u8> = VecDeque::new();
    let mut total_bytes: u64 = 0;
    let mut dropped_bytes: u64 = 0;
    let mut chunk = [0u8; 8192];

    loop {
        let Ok(n) = reader.read(&mut chunk).await else {
            break;
        };
        if n == 0 {
            break;
        }
        total_bytes = total_bytes.saturating_add(n as u64);
        let slice = &chunk[..n];

        let head_room = STREAM_CAP_BYTES_PER_END.saturating_sub(head.len());
        let head_take = head_room.min(slice.len());
        if head_take > 0 {
            head.extend_from_slice(&slice[..head_take]);
        }

        let rem = &slice[head_take..];
        if !rem.is_empty() {
            for &b in rem {
                if tail.len() >= STREAM_CAP_BYTES_PER_END {
                    tail.pop_front();
                    dropped_bytes = dropped_bytes.saturating_add(1);
                }
                tail.push_back(b);
            }
        }
    }

    if dropped_bytes == 0 {
        head.extend(tail);
        return String::from_utf8_lossy(&head).into_owned();
    }

    let head_str = String::from_utf8_lossy(&head);
    let tail_bytes: Vec<u8> = tail.into_iter().collect();
    let tail_str = String::from_utf8_lossy(&tail_bytes);
    format!(
        "{head_str}\n[... omitted ~{dropped_bytes} bytes from {total_bytes} total bytes ...]\n{tail_str}"
    )
}

fn resolve_command_cwd(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    requested_cwd: Option<&str>,
) -> Result<PathBuf, String> {
    if let Some(req) = requested_cwd.map(str::trim).filter(|s| !s.is_empty()) {
        let resolved = resolve_fs_target_path(paths, workspace_dir, req).map_err(|e| e.to_string())?;
        if !resolved.is_dir() {
            return Err(format!(
                "requested cwd '{}' does not exist or is not a directory",
                resolved.display()
            ));
        }
        return Ok(resolved);
    }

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
