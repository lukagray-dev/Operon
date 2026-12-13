//! Executor for `todo_create`.

use crate::context::types::TodoItem;
use crate::tools::session_tools::todo::store::create_todos;

use super::args::TodoCreateArgs;
use super::output::format_todos;

/// Appends `args.items` to `session_todos` and returns unified checklist text.
pub fn execute(session_todos: &mut Option<Vec<TodoItem>>, args: &TodoCreateArgs) -> String {
    let snapshot = create_todos(session_todos, &args.items);
    format_todos(&snapshot)
}
