//! Bind opaque conversation IDs to existing connector bundles and deduplicate messages.

use std::collections::VecDeque;
use std::io::ErrorKind;

use serde::{Deserialize, Serialize};

use crate::config::{
    atomic::{read_json_locked, write_json_locked},
    schema::{McpServerConfig, SessionMode},
};
use crate::error::{OperonError, Result};
use crate::session::store::{CreateSessionRequest, SessionStore};

use super::{InboundMessage, valid_connector_id};

const ROUTE_FILE: &str = "inbound.json";
const RECENT_MESSAGE_LIMIT: usize = 256;

#[derive(Deserialize, Serialize)]
struct Route {
    conversation_id: String,
    messages: VecDeque<String>,
}

/// Return a session only for a new, allowlisted event. The Desktop listener
/// serializes claims so a duplicate event never starts another turn.
pub async fn claim_message(
    store: &SessionStore,
    id: &str,
    config: &McpServerConfig,
    message: &InboundMessage,
) -> Result<Option<String>> {
    if !valid_connector_id(id) || !message.allowed(config) {
        return Ok(None);
    }
    // Use the existing session index for lookup. Conversation IDs never become
    // file names, and forks without an inbound sidecar never receive new messages.
    let index = store.config().load_index().await?;
    let locks = store.config().locks();
    for summary in index.sessions.iter().filter(|entry| {
        entry.mode == SessionMode::Work
            && entry.host.is_none()
            && entry.connector_id.as_deref() == Some(id)
            && entry
                .id
                .strip_prefix("chn_")
                .is_some_and(|suffix| suffix.parse::<ulid::Ulid>().is_ok())
    }) {
        let path = store
            .paths()
            .session_dir(&summary.id, summary.mode, summary.connector_id.as_deref())
            .join(ROUTE_FILE);
        let route = read_json_locked::<Route>(locks, &path).await;
        let mut route = match route {
            Ok(route) => route,
            Err(OperonError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if route.conversation_id == message.conversation_id {
            if !record(&mut route, &message.message_id) {
                return Ok(None);
            }
            write_json_locked(locks, &path, &route).await?;
            return Ok(Some(summary.id.clone()));
        }
    }

    let summary = store
        .create_session_with_peer(
            CreateSessionRequest {
                mode: SessionMode::Work,
                host: None,
                workspace_dir: config
                    .inbound
                    .as_ref()
                    .map(|inbound| inbound.workspace_dir.clone()),
                title: Some(
                    message
                        .text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(72)
                        .collect(),
                ),
                connector_id: Some(id.to_owned()),
            },
            Some(message.sender_id.clone()),
        )
        .await?;
    let route = Route {
        conversation_id: message.conversation_id.clone(),
        messages: VecDeque::from([message.message_id.clone()]),
    };
    write_json_locked(
        locks,
        &store
            .paths()
            .session_dir(&summary.id, summary.mode, summary.connector_id.as_deref())
            .join(ROUTE_FILE),
        &route,
    )
    .await?;
    Ok(Some(summary.id))
}

fn record(route: &mut Route, message_id: &str) -> bool {
    if route.messages.iter().any(|event| event == message_id) {
        return false;
    }
    route.messages.push_back(message_id.to_owned());
    while route.messages.len() > RECENT_MESSAGE_LIMIT {
        route.messages.pop_front();
    }
    true
}
