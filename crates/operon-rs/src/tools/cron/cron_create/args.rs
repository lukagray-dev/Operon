//! Model description and JSON argument contract for cron_create.

use serde_json::{Value, json};

#[derive(serde::Deserialize)]
pub struct Args {
    #[serde(flatten)]
    pub job: crate::cron::jobs::JobInput,
}

pub fn tool_description() -> &'static str {
    "Create a recurring Work task in the active workspace. Confirm the instructions, recurrence and time zone with the user when ambiguous."
}

pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "description": "Short task name"},
            "prompt": {"type": "string", "description": "Instructions for every run"},
            "schedule": {"type": "string", "description": "Standard five-field cron expression"},
            "timezone": {"type": "string", "description": "IANA time zone, such as Asia/Kolkata"},
            "enabled": {"type": "boolean", "description": "Whether automatic execution is enabled"}
        },
        "required": ["name", "prompt", "schedule", "timezone", "enabled"],
        "additionalProperties": false
    })
}
