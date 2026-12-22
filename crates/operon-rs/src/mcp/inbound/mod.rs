//! Receive messaging connector notifications and preserve their exact routing identifiers.

mod routing;
#[cfg(test)]
mod tests;

use std::time::Duration;

use rmcp::{
    ClientHandler,
    model::{CallToolRequestParams, ClientConfig, CustomNotification},
    service::{NotificationContext, RoleClient, RunningService},
};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;

use crate::config::{ConfigStore, schema::McpServerConfig};

pub use routing::claim_message;

pub const MESSAGE_NOTIFICATION: &str = "notifications/operon/message";
pub const REPLY_TOOL: &str = "operon_reply";
const INBOUND_EXTENSION: &str = "io.operon/inbound";

/// A connector-supplied message. IDs stay opaque, including WhatsApp LID JIDs
/// and chat or thread identifiers that differ from the sender's identifier.
#[derive(Debug, Deserialize)]
pub struct InboundMessage {
    pub message_id: String,
    pub sender_id: String,
    pub conversation_id: String,
    pub text: String,
}

impl InboundMessage {
    fn valid(&self) -> bool {
        [&self.message_id, &self.sender_id, &self.conversation_id]
            .into_iter()
            .all(|id| !id.trim().is_empty() && id.len() <= 512 && !id.chars().any(char::is_control))
            && !self.text.trim().is_empty()
            && self.text.len() <= 64 * 1024
    }

    /// The UI stores trimmed IDs. Compare only exact trimmed values so similar
    /// identifiers from different provider namespaces never authorize each other.
    pub fn allowed(&self, config: &McpServerConfig) -> bool {
        self.valid()
            && config.enabled
            && config.transport != crate::config::schema::McpTransport::Skills
            && config.inbound.as_ref().is_some_and(|inbound| {
                inbound.enabled
                    && inbound
                        .allowlist
                        .iter()
                        .any(|id| id.trim() == self.sender_id.trim())
            })
    }
}

/// Ensure a manually edited connector key cannot escape the connector session root.
pub fn valid_connector_id(id: &str) -> bool {
    let upper = id.to_ascii_uppercase();
    !id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && !matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !upper
            .strip_prefix("COM")
            .or_else(|| upper.strip_prefix("LPT"))
            .is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
}

struct MessageHandler {
    messages: mpsc::Sender<InboundMessage>,
    config: McpServerConfig,
}

impl ClientHandler for MessageHandler {
    fn get_info(&self) -> ClientConfig {
        // Distinguish the long-lived listener from test and Work connections
        // so bridges can avoid starting a second event poller for the account.
        let mut config = ClientConfig::default();
        config.capabilities.extensions =
            Some([(INBOUND_EXTENSION.into(), Default::default())].into());
        config
    }

    async fn on_custom_notification(
        &self,
        notification: CustomNotification,
        _: NotificationContext<RoleClient>,
    ) {
        if notification.method == MESSAGE_NOTIFICATION
            && let Ok(Some(message)) = notification.params_as::<InboundMessage>()
            && message.allowed(&self.config)
            && let Err(mpsc::error::TrySendError::Full(_)) = self.messages.try_send(message)
        {
            // Never stall the MCP protocol worker behind a long Work turn.
            tracing::warn!("Inbound MCP message queue is full");
        }
    }
}

pub struct InboundConnection {
    client: RunningService<RoleClient, MessageHandler>,
    messages: mpsc::Receiver<InboundMessage>,
}

impl InboundConnection {
    pub async fn connect(
        store: &ConfigStore,
        id: &str,
        config: &McpServerConfig,
    ) -> Result<Self, String> {
        let (tx, messages) = mpsc::channel(64);
        let handler = MessageHandler {
            messages: tx,
            config: config.clone(),
        };
        let client = super::client::connect_with(store, id, config, handler).await?;
        let tools =
            super::client::request("inbound reply capability check", client.list_all_tools())
                .await?;
        if !tools.iter().any(|tool| tool.name == REPLY_TOOL) {
            return Err("Connector does not advertise operon_reply.".into());
        }
        Ok(Self { client, messages })
    }

    pub async fn recv(&mut self) -> Option<InboundMessage> {
        loop {
            if self.client.is_closed() {
                return None;
            }
            match tokio::time::timeout(Duration::from_secs(2), self.messages.recv()).await {
                Ok(message) => return message,
                Err(_) => continue,
            }
        }
    }

    /// Only the connector receives its own original conversation and message IDs.
    pub async fn reply(&self, message: &InboundMessage, text: String) -> Result<(), String> {
        let arguments = json!({
            "conversation_id": message.conversation_id,
            "message_id": message.message_id,
            "text": text,
        });
        let params = CallToolRequestParams::new(REPLY_TOOL).with_arguments(
            arguments
                .as_object()
                .expect("reply argument object")
                .clone(),
        );
        let result = super::client::request("inbound reply", self.client.call_tool(params)).await?;
        if result.is_error == Some(true) {
            return Err("The MCP connector rejected the reply.".into());
        }
        Ok(())
    }
}
