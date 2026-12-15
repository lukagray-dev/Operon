//! Unit tests for `todo_update`.

use serde_json::json;

use crate::tools::session_tools::todo::todo_create;

use super::args::parse_args;
use super::executor::execute;

#[test]
fn transitions_statuses_and_reports_missing_ids() {
    let mut todos = None;
    let create_args = todo_create::args::parse_args(&json!({ "items": ["A", "B"] })).unwrap();
    let _ = todo_create::executor::execute(&mut todos, &create_args);

    let upd = parse_args(&json!({
        "updates": [
            { "id": "todo_01", "status": "completed" },
            { "id": "todo_02", "status": "in_progress", "content": "B updated" }
        ]
    }))
    .unwrap();
    let res = execute(&mut todos, &upd);
    assert!(!res.is_error);
    assert!(res.content.contains("[x] todo_01: A (completed)"));
    assert!(res.content.contains("[~] todo_02: B updated (in_progress)"));

    let bad =
        parse_args(&json!({ "updates": [{ "id": "todo_99", "status": "completed" }] })).unwrap();
    let bad_res = execute(&mut todos, &bad);
    assert!(bad_res.is_error);
    assert!(bad_res.content.contains("todo_99"));
}
