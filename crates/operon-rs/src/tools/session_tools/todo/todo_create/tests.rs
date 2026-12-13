//! Unit tests for `todo_create`.

use serde_json::json;

use super::args::parse_args;
use super::executor::execute;

#[test]
fn creates_sequential_todo_ids_and_formats_checklist() {
    let mut todos = None;
    let args = parse_args(&json!({ "items": ["Step 1", "Step 2"] })).unwrap();
    let out = execute(&mut todos, &args);
    assert!(out.contains("=== Session Todos (2 items) ==="));
    assert!(out.contains("[ ] todo_01: Step 1 (pending)"));
    assert!(out.contains("[ ] todo_02: Step 2 (pending)"));
}
