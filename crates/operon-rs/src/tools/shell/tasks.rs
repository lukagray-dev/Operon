//! Per-session background shell task registry (`TaskRegistry`) powering
//! `run_command` backgrounding (`wait_ms`, `is_daemon`) and `manage_task`.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin};
use tokio::sync::Notify;
use ulid::Ulid;

use super::run_command::executor::terminate_process_tree;
use super::run_command::output::MAX_COMMAND_OUTPUT_CHARS;

/// Maximum concurrent running background tasks allowed per session.
pub const MAX_TASKS_PER_SESSION: usize = 16;
/// Maximum number of completed/killed task records retained for status inspection.
pub const MAX_COMPLETED_TASKS_RETAINED: usize = 16;
/// Maximum UTF-8 payload accepted by `manage_task(action="send_input")`.
pub const MAX_TASK_INPUT_BYTES: usize = 64 * 1024;
/// Bytes retained at head & tail of each live task stream buffer.
const STREAM_CAP_BYTES_PER_END: usize = MAX_COMMAND_OUTPUT_CHARS * 2;

/// Thread-safe handle shared across turns of the same session via `SessionStore`.
pub type SharedTaskRegistry = Arc<tokio::sync::Mutex<TaskRegistry>>;

/// Lifecycle status of a managed background task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    /// Process is still running.
    Running,
    /// Process exited cleanly or with a non-zero exit code.
    Exited(i32),
    /// Process tree was terminated via `manage_task(action="kill")` or session cleanup.
    Killed,
    /// Waiting on the subprocess failed with an OS error.
    Failed(String),
}

impl TaskStatus {
    /// Whether the process is currently active.
    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }

    /// Concise display label for tool responses.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Running => "running".to_string(),
            Self::Exited(code) => format!("exited (code {code})"),
            Self::Killed => "killed".to_string(),
            Self::Failed(err) => format!("failed ({err})"),
        }
    }
}

/// Summary metadata returned by `TaskRegistry::list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSummary {
    /// Short unique task identifier (`task_...`).
    pub id: String,
    /// Original shell command string.
    pub command: String,
    /// Working directory where the process was spawned.
    pub cwd: PathBuf,
    /// Whether the task was started with `is_daemon = true`.
    pub is_daemon: bool,
    /// Elapsed milliseconds since launch (or until completion).
    pub elapsed_ms: u64,
    /// Current lifecycle state.
    pub status: TaskStatus,
}

/// Full point-in-time snapshot returned by `status`, `wait_for_exit`, and `kill`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSnapshot {
    /// Summary metadata.
    pub summary: TaskSummary,
    /// Captured `stdout` snapshot (bounded head + tail).
    pub stdout: String,
    /// Captured `stderr` snapshot (bounded head + tail).
    pub stderr: String,
}

/// Bounded in-memory head+tail buffer updated live while a child process runs.
#[derive(Debug, Default)]
pub struct TaskOutputBuffer {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    total_bytes: u64,
    dropped_bytes: u64,
}

impl TaskOutputBuffer {
    /// Appends raw bytes while keeping RAM strictly bounded.
    pub fn push(&mut self, slice: &[u8]) {
        if slice.is_empty() {
            return;
        }
        self.total_bytes = self.total_bytes.saturating_add(slice.len() as u64);
        let head_room = STREAM_CAP_BYTES_PER_END.saturating_sub(self.head.len());
        let head_take = head_room.min(slice.len());
        if head_take > 0 {
            self.head.extend_from_slice(&slice[..head_take]);
        }
        for &b in &slice[head_take..] {
            if self.tail.len() >= STREAM_CAP_BYTES_PER_END {
                self.tail.pop_front();
                self.dropped_bytes = self.dropped_bytes.saturating_add(1);
            }
            self.tail.push_back(b);
        }
    }

    /// Renders a UTF-8 snapshot of captured bytes so far.
    #[must_use]
    pub fn render(&self) -> String {
        if self.dropped_bytes == 0 {
            let mut combined = Vec::with_capacity(self.head.len() + self.tail.len());
            combined.extend_from_slice(&self.head);
            combined.extend(self.tail.iter().copied());
            return String::from_utf8_lossy(&combined).into_owned();
        }
        let head_str = String::from_utf8_lossy(&self.head);
        let tail_bytes: Vec<u8> = self.tail.iter().copied().collect();
        let tail_str = String::from_utf8_lossy(&tail_bytes);
        format!(
            "{head_str}\n[... omitted ~{} bytes from {} total bytes ...]\n{tail_str}",
            self.dropped_bytes, self.total_bytes
        )
    }
}

struct TaskRecord {
    id: String,
    command: String,
    cwd: PathBuf,
    is_daemon: bool,
    started_at: Instant,
    finished_elapsed_ms: Option<u64>,
    status: Arc<Mutex<TaskStatus>>,
    pid: Option<u32>,
    stdin: Option<ChildStdin>,
    stdout_buf: Arc<Mutex<TaskOutputBuffer>>,
    stderr_buf: Arc<Mutex<TaskOutputBuffer>>,
    child: Arc<tokio::sync::Mutex<Option<Child>>>,
    wait_done: Arc<Notify>,
    order_seq: u64,
}

impl TaskRecord {
    fn snapshot(&self) -> TaskSnapshot {
        let status = self.status.lock().expect("task status lock").clone();
        let elapsed_ms = self
            .finished_elapsed_ms
            .unwrap_or_else(|| self.started_at.elapsed().as_millis() as u64);
        let stdout = self.stdout_buf.lock().expect("stdout buffer lock").render();
        let stderr = self.stderr_buf.lock().expect("stderr buffer lock").render();
        TaskSnapshot {
            summary: TaskSummary {
                id: self.id.clone(),
                command: self.command.clone(),
                cwd: self.cwd.clone(),
                is_daemon: self.is_daemon,
                elapsed_ms,
                status,
            },
            stdout,
            stderr,
        }
    }
}

/// Manages background subprocesses spawned by `run_command` within one session.
#[derive(Default)]
pub struct TaskRegistry {
    tasks: HashMap<String, TaskRecord>,
    next_seq: u64,
}

impl std::fmt::Debug for TaskRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskRegistry")
            .field("task_count", &self.tasks.len())
            .finish()
    }
}

impl TaskRegistry {
    /// Creates an empty [`TaskRegistry`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an already-spawned [`Child`] (with piped stdin/stdout/stderr),
    /// starts live stream readers and a background reaper task, and returns its `task_id`.
    pub fn register_spawned(
        &mut self,
        command: String,
        cwd: PathBuf,
        is_daemon: bool,
        mut child: Child,
    ) -> Result<String, String> {
        let running_count = self
            .tasks
            .values()
            .filter(|rec| rec.status.lock().expect("task status lock").is_running())
            .count();
        if running_count >= MAX_TASKS_PER_SESSION {
            return Err(format!(
                "Maximum of {MAX_TASKS_PER_SESSION} concurrent background tasks reached. Stop an existing task with `manage_task(action=\"kill\")` first."
            ));
        }
        self.prune_completed();

        let ulid = Ulid::new().to_string();
        let short = &ulid[ulid.len().saturating_sub(8)..];
        let id = format!("task_{}", short.to_ascii_lowercase());
        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();

        let stdout_buf = Arc::new(Mutex::new(TaskOutputBuffer::default()));
        let stderr_buf = Arc::new(Mutex::new(TaskOutputBuffer::default()));
        let status = Arc::new(Mutex::new(TaskStatus::Running));
        let wait_done = Arc::new(Notify::new());
        let child_arc = Arc::new(tokio::sync::Mutex::new(Some(child)));

        if let Some(reader) = stdout_pipe {
            spawn_live_reader(reader, Arc::clone(&stdout_buf));
        }
        if let Some(reader) = stderr_pipe {
            spawn_live_reader(reader, Arc::clone(&stderr_buf));
        }

        // Background reaper updates status when the child exits on its own.
        let reaper_child = Arc::clone(&child_arc);
        let reaper_status = Arc::clone(&status);
        let reaper_notify = Arc::clone(&wait_done);
        tokio::spawn(async move {
            loop {
                let outcome = {
                    let mut guard = reaper_child.lock().await;
                    let Some(proc_child) = guard.as_mut() else {
                        break;
                    };
                    proc_child.try_wait()
                };
                match outcome {
                    Ok(Some(exit)) => {
                        let mut st = reaper_status.lock().expect("task status lock");
                        if st.is_running() {
                            *st = TaskStatus::Exited(exit.code().unwrap_or(-1));
                        }
                        drop(st);
                        reaper_notify.notify_waiters();
                        break;
                    }
                    Ok(None) => {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Err(err) => {
                        let mut st = reaper_status.lock().expect("task status lock");
                        if st.is_running() {
                            *st = TaskStatus::Failed(err.to_string());
                        }
                        drop(st);
                        reaper_notify.notify_waiters();
                        break;
                    }
                }
            }
        });

        self.next_seq = self.next_seq.saturating_add(1);
        let seq = self.next_seq;
        self.tasks.insert(
            id.clone(),
            TaskRecord {
                id: id.clone(),
                command,
                cwd,
                is_daemon,
                started_at: Instant::now(),
                finished_elapsed_ms: None,
                status,
                pid,
                stdin,
                stdout_buf,
                stderr_buf,
                child: child_arc,
                wait_done,
                order_seq: seq,
            },
        );
        Ok(id)
    }

    /// Returns a [`Notify`] handle signaled when `task_id` terminates.
    #[must_use]
    pub fn notify_handle(&self, task_id: &str) -> Option<Arc<Notify>> {
        self.tasks
            .get(task_id)
            .map(|rec| Arc::clone(&rec.wait_done))
    }

    /// Lists all tracked tasks (running first, then most recently launched).
    #[must_use]
    pub fn list(&self) -> Vec<TaskSummary> {
        let mut records: Vec<&TaskRecord> = self.tasks.values().collect();
        records.sort_by_key(|r| r.order_seq);
        records.into_iter().map(|r| r.snapshot().summary).collect()
    }

    /// Returns a live snapshot of `task_id`.
    pub fn status(&mut self, task_id: &str) -> Result<TaskSnapshot, String> {
        let rec = self
            .tasks
            .get_mut(task_id)
            .ok_or_else(|| format!("Unknown task_id '{task_id}'. Call `manage_task(action=\"list\")` to see active tasks."))?;
        let snap = rec.snapshot();
        if !snap.summary.status.is_running() && rec.finished_elapsed_ms.is_none() {
            rec.finished_elapsed_ms = Some(snap.summary.elapsed_ms);
        }
        Ok(snap)
    }

    /// Writes UTF-8 bytes into a running task's `stdin` and flushes immediately.
    pub async fn send_input(&mut self, task_id: &str, data: &str) -> Result<(), String> {
        if data.len() > MAX_TASK_INPUT_BYTES {
            return Err(format!(
                "Input payload exceeds maximum of {MAX_TASK_INPUT_BYTES} bytes."
            ));
        }
        let rec = self
            .tasks
            .get_mut(task_id)
            .ok_or_else(|| format!("Unknown task_id '{task_id}'."))?;
        if !rec.status.lock().expect("task status lock").is_running() {
            return Err(format!("Task '{task_id}' is no longer running."));
        }
        let Some(stdin) = rec.stdin.as_mut() else {
            return Err(format!(
                "Task '{task_id}' does not have an open stdin pipe."
            ));
        };
        stdin
            .write_all(data.as_bytes())
            .await
            .map_err(|err| format!("Failed writing to task '{task_id}' stdin: {err}"))?;
        stdin
            .flush()
            .await
            .map_err(|err| format!("Failed flushing task '{task_id}' stdin: {err}"))?;
        Ok(())
    }

    /// Kills the full process tree for `task_id` and returns its final snapshot.
    pub async fn kill(&mut self, task_id: &str) -> Result<TaskSnapshot, String> {
        let (child_arc, pid, status_arc, wait_done) = {
            let rec = self
                .tasks
                .get_mut(task_id)
                .ok_or_else(|| format!("Unknown task_id '{task_id}'."))?;
            rec.stdin = None;
            (
                Arc::clone(&rec.child),
                rec.pid,
                Arc::clone(&rec.status),
                Arc::clone(&rec.wait_done),
            )
        };

        if let Some(mut child) = child_arc.lock().await.take() {
            terminate_process_tree(&mut child, pid).await;
        }
        {
            let mut st = status_arc.lock().expect("task status lock");
            if st.is_running() {
                *st = TaskStatus::Killed;
            }
        }
        wait_done.notify_waiters();
        // Give reader tasks a brief moment to flush final trailing bytes.
        tokio::time::sleep(Duration::from_millis(40)).await;
        self.status(task_id)
    }

    /// Terminates every running task in this session (invoked on `session.delete`).
    pub async fn kill_all(&mut self) {
        let ids: Vec<String> = self
            .tasks
            .iter()
            .filter(|(_, r)| r.status.lock().expect("task status lock").is_running())
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            let _ = self.kill(&id).await;
        }
        self.tasks.clear();
    }

    fn prune_completed(&mut self) {
        let mut completed: Vec<(u64, String)> = self
            .tasks
            .iter()
            .filter(|(_, r)| !r.status.lock().expect("task status lock").is_running())
            .map(|(id, r)| (r.order_seq, id.clone()))
            .collect();
        if completed.len() <= MAX_COMPLETED_TASKS_RETAINED {
            return;
        }
        completed.sort_by_key(|(seq, _)| *seq);
        let drop_count = completed.len() - MAX_COMPLETED_TASKS_RETAINED;
        for (_, id) in completed.into_iter().take(drop_count) {
            self.tasks.remove(&id);
        }
    }
}

fn spawn_live_reader<R: AsyncRead + Send + Unpin + 'static>(
    mut reader: R,
    buf: Arc<Mutex<TaskOutputBuffer>>,
) {
    tokio::spawn(async move {
        let mut chunk = [0u8; 4096];
        while let Ok(n) = reader.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            buf.lock()
                .expect("task output buffer lock")
                .push(&chunk[..n]);
        }
    });
}
