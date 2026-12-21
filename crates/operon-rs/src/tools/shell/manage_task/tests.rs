use std::sync::Arc;

use serde_json::json;
use tokio::sync::Mutex;

use crate::config::OperonPaths;
use crate::tools::shell::run_command::{args::RunCommandArgs, executor::execute_with_tasks};
use crate::tools::shell::tasks::{SharedTaskRegistry, TaskRegistry};

use super::args::{ManageTaskAction, parse_args};
use super::executor::execute;

fn temp_paths(label: &str) -> (std::path::PathBuf, OperonPaths) {
    let root =
        std::env::temp_dir().join(format!("operon-manage-task-{label}-{}", ulid::Ulid::new()));
    let paths = OperonPaths::from_root(&root);
    let _ = std::fs::create_dir_all(paths.workspace_dir());
    (root, paths)
}

#[test]
fn parses_and_validates_manage_task_args() {
    let list = parse_args(&json!({ "action": "list" })).expect("list args");
    assert_eq!(list.action, ManageTaskAction::List);
    assert!(list.task_id.is_none());

    assert!(parse_args(&json!({ "action": "status" })).is_err());
    assert!(parse_args(&json!({ "action": "send_input", "task_id": "task_1" })).is_err());
    assert!(parse_args(&json!({ "action": "bogus" })).is_err());

    let send = parse_args(&json!({
        "action": "send_input",
        "task_id": "task_abc",
        "input": "hello\n"
    }))
    .expect("send_input args");
    assert_eq!(send.task_id.as_deref(), Some("task_abc"));
    assert_eq!(send.input.as_deref(), Some("hello\n"));
}

#[tokio::test]
async fn backgrounds_slow_command_checks_status_and_kills_cleanly() {
    let (root, paths) = temp_paths("bg-kill");
    let tasks: SharedTaskRegistry = Arc::new(Mutex::new(TaskRegistry::new()));

    #[cfg(windows)]
    let cmd = "Write-Output 'started-marker'; Start-Sleep -Seconds 30".to_string();
    #[cfg(not(windows))]
    let cmd = "echo started-marker; sleep 30".to_string();

    let run_res = execute_with_tasks(
        &paths,
        None,
        &tasks,
        &RunCommandArgs {
            command: cmd,
            cwd: None,
            timeout_secs: 30,
            wait_ms: Some(1_000),
            is_daemon: true,
        },
    )
    .await;
    assert!(!run_res.is_error, "{}", run_res.content);
    assert!(
        run_res.content.contains("still running in background"),
        "{}",
        run_res.content
    );

    let marker = "task_id: ";
    let idx = run_res.content.find(marker).expect("task_id marker") + marker.len();
    let task_id = run_res.content[idx..]
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .expect("task id")
        .to_string();

    let list_res = execute(
        Some(&tasks),
        &parse_args(&json!({ "action": "list" })).unwrap(),
    )
    .await;
    assert!(!list_res.is_error);
    assert!(list_res.content.contains(&task_id));

    let status_res = execute(
        Some(&tasks),
        &parse_args(&json!({ "action": "status", "task_id": task_id })).unwrap(),
    )
    .await;
    assert!(!status_res.is_error);
    assert!(
        status_res.content.contains("started-marker"),
        "{}",
        status_res.content
    );

    let kill_res = execute(
        Some(&tasks),
        &parse_args(&json!({ "action": "kill", "task_id": task_id })).unwrap(),
    )
    .await;
    assert!(!kill_res.is_error);
    assert!(kill_res.content.contains("killed"), "{}", kill_res.content);

    tasks.lock().await.kill_all().await;
    let _ = std::fs::remove_dir_all(&root);
}
