//! Model-facing schema and arguments for selecting one server.

use serde::Deserialize;
use serde_json::{Value, json};

pub const DESCRIPTION: &str = "Load eligible tools for one MCP server by its configured server ID. Use list_mcp to find a server for the task.";

pub fn schema() -> Value {
    json!({"type":"object","properties":{"server_id":{"type":"string"}},"required":["server_id"],"additionalProperties":false})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoadArgs {
    pub(super) server_id: String,
}
