//! Send the persisted final answer to an explicitly configured outbound MCP target.

use rmcp::model::CallToolRequestParams;
use serde_json::json;

use crate::config::schema::CronDeliveryConfig;
use crate::context::types::{ContentBlock, MessageKind, MessageRole};
use crate::mcp::{client, inbound::valid_connector_id};
use crate::session::store::SessionStore;

/// Reserved host-only MCP capability for unsolicited messages.
pub const SEND_TOOL: &str = "operon_send";

pub fn valid_target(delivery: &CronDeliveryConfig) -> bool {
    valid_connector_id(&delivery.connector_id)
        && !delivery.target_id.trim().is_empty()
        && delivery.target_id.len() <= 512
        && !delivery.target_id.chars().any(char::is_control)
}

pub async fn send(
    store: &SessionStore,
    session_id: &str,
    delivery: &CronDeliveryConfig,
) -> Result<(), String> {
    if !valid_target(delivery) {
        return Err("Invalid Schedule delivery destination.".into());
    }
    let bundle = store
        .load_bundle(session_id)
        .await
        .map_err(|error| error.to_string())?;
    let text = bundle
        .messages
        .last()
        .filter(|message| {
            message.role == MessageRole::Assistant && message.kind == MessageKind::Message
        })
        .map(|message| {
            message
                .content
                .iter()
                .filter_map(|block| match block {
                    ContentBlock::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(
                    "
",
                )
        })
        .filter(|text| !text.trim().is_empty())
        .ok_or("The completed session has no answer to deliver.")?;

    let config = store
        .config()
        .load_mcp()
        .await
        .map_err(|error| error.to_string())?;
    let connector = config
        .servers
        .get(&delivery.connector_id)
        .filter(|connector| connector.enabled)
        .ok_or("Schedule delivery connector is missing or disabled.")?;
    let connection = client::connect(store.config(), &delivery.connector_id, connector).await?;
    // Check the reserved capability on this connection before sending any result.
    let tools = client::request("Schedule delivery discovery", connection.list_all_tools()).await?;
    if !tools.iter().any(|tool| tool.name == SEND_TOOL) {
        return Err("This connector does not expose operon_send for scheduled messages.".into());
    }
    let args = json!({ "target_id": delivery.target_id, "text": text });
    let params = CallToolRequestParams::new(SEND_TOOL)
        .with_arguments(args.as_object().expect("send argument object").clone());
    let result = client::request("Schedule delivery", connection.call_tool(params)).await?;
    if result.is_error == Some(true) {
        return Err("The connector rejected the scheduled message.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_opaque_targets_and_rejects_malformed_routes() {
        let mut route = CronDeliveryConfig {
            connector_id: "whatsapp".into(),
            target_id: "15551234567@lid".into(),
        };
        assert!(valid_target(&route));
        route.target_id.push('\n');
        assert!(!valid_target(&route));
        route.target_id = "channel".into();
        route.connector_id = "../connector".into();
        assert!(!valid_target(&route));
    }
}
