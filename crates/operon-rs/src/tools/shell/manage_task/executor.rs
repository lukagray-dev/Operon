//! Executor for `manage_task` operating on the current session's `TaskRegistry`.

use crate::tools::shell::tasks::SharedTaskRegistry;

use super::args::{ManageTaskAction, ManageTaskArgs};
use super::error::format_manage_task_error;
use super::output::{format_task_list, format_task_snapshot};

/// Outcome of executing `manage_task`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManageTaskExecution {
    /// Formatted raw-text response.
    pub content: String,
    /// `true` when the requested task could not be found or action failed.
    pub is_error: bool,
}

/// Executes `args` against `tasks`.
pub async fn execute(
    tasks: Option<&SharedTaskRegistry>,
    args: &ManageTaskArgs,
) -> ManageTaskExecution {
    let Some(tasks) = tasks else {
        return ManageTaskExecution {
            content: format_manage_task_error(
                "Registry Unavailable",
                "This host or session does not support background shell tasks.",
                &format!("action='{}'", args.action.as_str()),
                "Run `manage_task` inside a non-mobile Work session.",
            ),
            is_error: true,
        };
    };

    match args.action {
        ManageTaskAction::List => {
            let summaries = tasks.lock().await.list();
            ManageTaskExecution {
                content: format_task_list(&summaries),
                is_error: false,
            }
        }
        ManageTaskAction::Status => {
            let task_id = args.task_id.as_deref().unwrap_or("");
            let res = tasks.lock().await.status(task_id);
            match res {
                Ok(snap) => ManageTaskExecution {
                    content: format_task_snapshot("Task Status", &snap),
                    is_error: false,
                },
                Err(msg) => ManageTaskExecution {
                    content: format_manage_task_error(
                        "Task Not Found",
                        &msg,
                        &format!("task_id='{task_id}'"),
                        "Call `manage_task(action=\"list\")` to inspect active and recent task IDs.",
                    ),
                    is_error: true,
                },
            }
        }
        ManageTaskAction::SendInput => {
            let task_id = args.task_id.as_deref().unwrap_or("");
            let payload = args.input.as_deref().unwrap_or("");
            let res = tasks.lock().await.send_input(task_id, payload).await;
            match res {
                Ok(()) => ManageTaskExecution {
                    content: format!(
                        "=== Input sent to task '{task_id}' ({} bytes) ===",
                        payload.len()
                    ),
                    is_error: false,
                },
                Err(msg) => ManageTaskExecution {
                    content: format_manage_task_error(
                        "Failed to Send Input",
                        &msg,
                        &format!("task_id='{task_id}'"),
                        "Verify the task is still running with `manage_task(action=\"status\")`.",
                    ),
                    is_error: true,
                },
            }
        }
        ManageTaskAction::Kill => {
            let task_id = args.task_id.as_deref().unwrap_or("");
            let res = tasks.lock().await.kill(task_id).await;
            match res {
                Ok(snap) => ManageTaskExecution {
                    content: format_task_snapshot("Task Killed", &snap),
                    is_error: false,
                },
                Err(msg) => ManageTaskExecution {
                    content: format_manage_task_error(
                        "Failed to Kill Task",
                        &msg,
                        &format!("task_id='{task_id}'"),
                        "Call `manage_task(action=\"list\")` to confirm the task ID.",
                    ),
                    is_error: true,
                },
            }
        }
    }
}
