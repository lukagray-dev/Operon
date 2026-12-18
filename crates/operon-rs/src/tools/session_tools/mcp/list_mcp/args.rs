//! Model-facing discovery schema and validation.

use serde_json::{Value, json};

pub const DESCRIPTION: &str = "List available MCP server IDs and short descriptions. Pass a server ID to load_mcp_tools to load its tools.";

pub fn schema() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

pub(super) fn validate(input: &Value) -> Result<(), String> {
    if !input.as_object().is_some_and(serde_json::Map::is_empty) {
        return Err("Pass an empty object to list_mcp.".into());
    }
    Ok(())
}
