//! Executor for `todo_update`.

use crate::context::types::TodoItem;
use crate::tools::session_tools::todo::store::update_todos;

use super::args::TodoUpdateArgs;
use super::error::format_todo_update_error;
use super::output::format_todos;

/// Outcome of executing `todo_update`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoUpdateExecution {
    /// Updated checklist text or 3-part error banner.
    pub content: String,
    /// `true` if any requested todo ID was missing.
    pub is_error: bool,
}

/// Applies `args.updates` to `session_todos`.
pub fn execute(
    session_todos: &mut Option<Vec<TodoItem>>,
    args: &TodoUpdateArgs,
) -> TodoUpdateExecution {
    match update_todos(session_todos, &args.updates) {
        Ok(list) => TodoUpdateExecution {
            content: format_todos(&list),
            is_error: false,
        },
        Err(missing_ids) => TodoUpdateExecution {
            content: format_todo_update_error(
                &format!("Todo ID(s) not found: {}.", missing_ids.join(", ")),
                "Unknown IDs cannot be updated.",
                "Call `todo_list` to inspect existing todo IDs and retry with valid IDs.",
            ),
            is_error: true,
        },
    }
}
