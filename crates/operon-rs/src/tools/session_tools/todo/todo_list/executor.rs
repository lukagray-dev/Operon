//! Executor for `todo_list`.

use crate::context::types::TodoItem;

use super::output::format_todos;

/// Returns the formatted session todo checklist (never empty).
#[must_use]
pub fn execute(session_todos: Option<&[TodoItem]>) -> String {
    format_todos(session_todos.unwrap_or(&[]))
}
