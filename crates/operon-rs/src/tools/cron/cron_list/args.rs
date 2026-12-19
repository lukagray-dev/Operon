//! Model description and JSON argument contract for cron_list.

use serde_json::{Value, json};

pub fn tool_description() -> &'static str {
    "List scheduled Work tasks on this device, including next run times and last results."
}

pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {

        },
        "required": [],
        "additionalProperties": false
    })
}
