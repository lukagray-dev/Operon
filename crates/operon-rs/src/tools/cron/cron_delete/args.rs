//! Model description and JSON argument contract for cron_delete.

use serde_json::{Value, json};

#[derive(serde::Deserialize)]
pub struct Args {
    pub id: String,
}

pub fn tool_description() -> &'static str {
    "Delete the scheduled task with the given ID. Use cron_list to find the ID."
}

pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "Job ID from cron_list"}
        },
        "required": ["id"],
        "additionalProperties": false
    })
}
