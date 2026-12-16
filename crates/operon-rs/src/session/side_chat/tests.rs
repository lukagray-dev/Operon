//! Uses a local provider endpoint to verify what Side Question sends and stores.

use super::*;
use crate::config::{ConfigStore, OperonPaths, bootstrap_operon_dir};
use crate::providers::SecretString;
use crate::session::CreateSessionRequest;
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn answers_and_cancels_with_private_history_and_no_parent_writes() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("operon-side-chat-{}", ulid::Ulid::new())));
    let paths = OperonPaths::from_root(&fixture.0);
    bootstrap_operon_dir(&paths).unwrap();
    let store = SessionStore::new(ConfigStore::new(paths));
    let parent = store
        .create_session(CreateSessionRequest {
            mode: SessionMode::Work,
            host: None,
            workspace_dir: None,
            title: None,
            connector_id: None,
        })
        .await
        .unwrap();
    let mut bundle = store.load_bundle(&parent.id).await.unwrap();
    bundle
        .messages
        .push(message(MessageRole::User, "Parent subject"));
    bundle
        .messages
        .push(message(MessageRole::Assistant, "Recent parent answer"));
    bundle
        .messages
        .push(message(MessageRole::Tool, "Private tool data"));
    store.save_bundle_and_sync_index(&bundle).await.unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (requests_tx, mut requests) = mpsc::channel::<Value>(8);
    let mut profile = store.config().load_profile_raw().await.unwrap();
    let openai = profile.providers.get_mut("openai").unwrap();
    openai.api_key = SecretString::new("fixture-key");
    openai.base_url = format!("http://{}/v1", listener.local_addr().unwrap());
    openai.enabled = true;
    store.config().save_profile(profile).await.unwrap();
    let server = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let tx = requests_tx.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(socket);
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                let is_get = line.starts_with("GET ");
                let mut length = 0;
                loop {
                    line.clear();
                    if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((key, value)) = line.split_once(':')
                        && key.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).await.unwrap();
                let reply = if is_get {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                } else {
                    let value: Value = serde_json::from_slice(&body).unwrap();
                    let wait_for_cancel = value.to_string().contains("Hold this reply");
                    tx.send(value).await.unwrap();
                    if wait_for_cancel {
                        // This request deliberately never returns a model answer.
                        let _ = reader.read(&mut [0; 1]).await;
                        return;
                    }
                    let body = concat!(
                        "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Compare the parent context\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Side \"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"answer\"}}]}\n\n",
                        "data: [DONE]\n\n"
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = reader.get_mut().write_all(reply.as_bytes()).await;
            });
        }
    });
    let chats = SideChats::default();
    let http = ProviderHttpClient::new();
    let request = |turn: &str, prompt: &str| SideQuestion {
        thread_id: "thread-a".into(),
        turn_id: turn.into(),
        session_id: Some(parent.id.clone()),
        mode: SessionMode::Work,
        provider: Some("openai".into()),
        model: Some("gpt-4o".into()),
        reasoning: None,
        context_excerpt: None,
        prompt: prompt.into(),
    };
    let mut deltas = vec![];
    let answer = chats
        .send(
            &store,
            &http,
            request("turn-a", "First side question"),
            |kind, text| deltas.push((kind, text.to_owned())),
        )
        .await
        .unwrap();
    assert_eq!(answer.response_markdown, "Side answer");
    assert!(matches!(deltas[0].0, SideDeltaKind::Thinking));
    assert_eq!(deltas[1].1, "Side ");
    assert_eq!(deltas[2].1, "answer");
    let first_payload = requests.recv().await.unwrap();
    assert!(first_payload["tools"].as_array().is_none_or(Vec::is_empty));
    let first_body = first_payload.to_string();
    assert!(first_body.contains("Parent subject") && first_body.contains("Recent parent answer"));
    assert!(!first_body.contains("Private tool data"));

    // Simulate restarting the daemon before reopening the thread.
    let chats = SideChats::default();
    let slow = chats.send(
        &store,
        &http,
        request("turn-b", "Hold this reply"),
        |_, _| {},
    );
    let cancel = async {
        let second_payload = requests.recv().await.unwrap().to_string();
        assert!(
            second_payload.contains("First side question")
                && second_payload.contains("Side answer")
        );
        assert!(!chats.cancel("thread-a", "turn-a").await);
        assert!(chats.cancel("thread-a", "turn-b").await);
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(slow, cancel)
    })
    .await
    .unwrap();
    assert!(result.unwrap().cancelled);
    assert_eq!(super::list(&store).await.unwrap().len(), 1);
    let saved = super::get(&store, "thread-a").await.unwrap();
    assert_eq!(saved.turns.len(), 2);
    assert_eq!(saved.turns[0].response_markdown, "Side answer");
    assert_eq!(saved.turns[0].thinking, "Compare the parent context");
    assert!(saved.turns[1].status == super::TurnStatus::Cancelled);
    assert!(chats.delete(&store, "thread-a").await.unwrap());
    assert!(super::list(&store).await.unwrap().is_empty());
    assert_eq!(
        store.load_bundle(&parent.id).await.unwrap().messages,
        bundle.messages
    );
    server.abort();
}
