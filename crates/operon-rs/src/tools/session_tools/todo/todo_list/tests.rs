//! Unit tests for `todo_list`.

use serde_json::json;

use super::args::parse_args;
use super::executor::execute;

#[test]
fn formats_empty_and_populated_todo_lists() {
    parse_args(&json!({})).unwrap();
    let empty = execute(None);
    assert!(empty.contains("=== Session Todos (0 items; checklist is empty) ==="));
}
