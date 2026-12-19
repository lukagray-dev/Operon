//! Model description and JSON argument contract for cron_edit.

use serde_json::{Value, json};

#[derive(serde::Deserialize)]
pub struct Args {
    pub id: String,
    #[serde(flatten)]
    pub job: crate::cron::jobs::JobInput,
}

pub fn tool_description() -> &'static str {
    "Replace the editable fields of an existing scheduled task, including enabling or pausing it. Use cron_list to resolve its ID and preserve fields the user did not ask to change."
}

pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "Job ID from cron_list"},
            "name": {"type": "string", "description": "Short task name"},
            "prompt": {"type": "string", "description": "Instructions for every run"},
            "schedule": {"type": "string", "description": "Standard five-field cron expression"},
            "timezone": {"type": "string", "description": "IANA time zone, such as Asia/Kolkata"},
            "enabled": {"type": "boolean", "description": "Whether automatic execution is enabled"}
        },
        "required": ["id", "name", "prompt", "schedule", "timezone", "enabled"],
        "additionalProperties": false
    })
}
