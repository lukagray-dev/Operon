//! Check allowlisting and durable channel routing against an isolated Operon home.

use crate::config::{OperonPaths, bootstrap_operon_dir, schema::SessionMode};
use crate::session::SessionStore;
use serde_json::{Value, json};

use super::*;

struct Fixture(std::path::PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn connector(enabled: bool) -> McpServerConfig {
    serde_json::from_value(json!({
        "enabled": enabled,
        "transport": "stdio",
        "command": "fixture",
        "inbound": {"enabled": true, "allowlist": [" 123@lid "], "workspace_dir": "~/.operon/workspace"}
    })).unwrap()
}

fn message(sender: &str, conversation: &str, id: &str) -> InboundMessage {
    InboundMessage {
        sender_id: sender.into(),
        conversation_id: conversation.into(),
        message_id: id.into(),
        text: "Hello from the channel".into(),
    }
}

#[tokio::test]
async fn routes_opaque_conversation_ids_and_deduplicates_after_reopening() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("operon-inbound-{}", uuid::Uuid::new_v4())));
    let paths = OperonPaths::from_root(&fixture.0);
    bootstrap_operon_dir(&paths).unwrap();
    let store = SessionStore::new(ConfigStore::new(paths.clone()));
    let config = connector(true);
    let id = "mcp_whatsapp";
    let event = message("123@lid", "thread/name@lid", "event-1");

    for (key, candidate, input) in [
        (
            id,
            config.clone(),
            message("123@s.whatsapp.net", "thread/name@lid", "other"),
        ),
        (
            id,
            connector(false),
            message("123@lid", "thread/name@lid", "off"),
        ),
        (
            "../outside",
            config.clone(),
            message("123@lid", "thread/name@lid", "invalid-id"),
        ),
    ] {
        assert!(
            claim_message(&store, key, &candidate, &input)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert!(
        store
            .config()
            .load_index()
            .await
            .unwrap()
            .sessions
            .is_empty()
    );
    let first = claim_message(&store, id, &config, &event)
        .await
        .unwrap()
        .unwrap();
    let dir = paths.connector_sessions_dir().join(id).join(&first);
    assert!(dir.join(format!("{first}.json")).is_file());
    let bundle = store.load_bundle(&first).await.unwrap();
    assert_eq!(bundle.mode, SessionMode::Work);
    assert_eq!(bundle.host, None);
    assert_eq!(bundle.connector_id.as_deref(), Some(id));
    assert_eq!(bundle.connector_peer_id.as_deref(), Some("123@lid"));
    assert_eq!(bundle.workspace_dir.as_deref(), Some("~/.operon/workspace"));
    let routing: Value =
        serde_json::from_slice(&std::fs::read(dir.join("inbound.json")).unwrap()).unwrap();
    assert_eq!(routing["conversation_id"], "thread/name@lid");

    let reopened = SessionStore::new(ConfigStore::new(paths));
    assert!(
        claim_message(&reopened, id, &config, &event)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        claim_message(
            &reopened,
            id,
            &config,
            &message("123@lid", "thread/name@lid", "event-2")
        )
        .await
        .unwrap()
        .as_deref(),
        Some(first.as_str())
    );
    let other = claim_message(
        &reopened,
        id,
        &config,
        &message("123@lid", "different-room", "event-2"),
    )
    .await
    .unwrap()
    .unwrap();
    assert_ne!(first, other);
    let other_connector = claim_message(&reopened, "mcp_telegram", &config, &event)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(first, other_connector);
}
