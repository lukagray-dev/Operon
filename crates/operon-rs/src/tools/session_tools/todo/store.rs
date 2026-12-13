//! Session-scoped todo checklist helpers backing `todo_create`, `todo_update`, and `todo_list`.

use crate::context::types::{TodoItem, TodoStatus};

/// One update request targeting an existing `todo_XX` item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoUpdateEntry {
    /// Target todo ID (e.g. `"todo_01"`).
    pub id: String,
    /// Optional updated status.
    pub status: Option<TodoStatus>,
    /// Optional updated task text.
    pub content: Option<String>,
}

/// Appends new `Pending` todo items with sequential `todo_01`, `todo_02`, ... identifiers.
pub fn create_todos(todos_opt: &mut Option<Vec<TodoItem>>, items: &[String]) -> Vec<TodoItem> {
    let list = todos_opt.get_or_insert_with(Vec::new);
    let start_num = list
        .iter()
        .filter_map(|t| t.id.strip_prefix("todo_")?.parse::<usize>().ok())
        .max()
        .unwrap_or(0)
        + 1;

    for (offset, text) in items.iter().enumerate() {
        let num = start_num + offset;
        list.push(TodoItem {
            id: format!("todo_{num:02}"),
            content: text.clone(),
            status: TodoStatus::Pending,
        });
    }

    list.clone()
}

/// Applies `updates` to existing todo items, returning missing IDs if any target wasn't found.
pub fn update_todos(
    todos_opt: &mut Option<Vec<TodoItem>>,
    updates: &[TodoUpdateEntry],
) -> Result<Vec<TodoItem>, Vec<String>> {
    let list = todos_opt.get_or_insert_with(Vec::new);
    let mut missing = Vec::new();

    for upd in updates {
        let Some(target) = list.iter_mut().find(|item| item.id == upd.id) else {
            missing.push(upd.id.clone());
            continue;
        };
        if let Some(status) = upd.status {
            target.status = status;
        }
        if let Some(content) = &upd.content {
            target.content = content.clone();
        }
    }

    if missing.is_empty() {
        Ok(list.clone())
    } else {
        Err(missing)
    }
}

/// Formats `session.todos` into the unified raw-text banner (`docs/TOOLS-AND-RESEARCH.md` §3.6).
#[must_use]
pub fn format_todos(todos: &[TodoItem]) -> String {
    if todos.is_empty() {
        return "=== Session Todos (0 items; checklist is empty) ===".to_string();
    }
    let mut lines = Vec::with_capacity(todos.len() + 1);
    lines.push(format!("=== Session Todos ({} items) ===", todos.len()));
    for item in todos {
        let (checkbox, status_label) = match item.status {
            TodoStatus::Completed => ("x", "completed"),
            TodoStatus::InProgress => ("~", "in_progress"),
            TodoStatus::Pending => (" ", "pending"),
        };
        lines.push(format!(
            "[{checkbox}] {}: {} ({status_label})",
            item.id, item.content
        ));
    }
    lines.join("\n")
}
