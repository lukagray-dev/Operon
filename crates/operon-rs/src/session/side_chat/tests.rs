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
    let side_file = store
        .session_dir_for_bundle(&bundle)
        .join("side_thread-a.json");
    assert!(side_file.is_file());
    assert!(!store.paths().root().join("side-chats").exists());
    assert_eq!(super::list(&store).await.unwrap().len(), 1);
    let saved = super::get(&store, "thread-a").await.unwrap();
    assert_eq!(saved.turns.len(), 2);
    assert_eq!(saved.turns[0].response_markdown, "Side answer");
    assert_eq!(saved.turns[0].thinking, "Compare the parent context");
    assert!(saved.turns[1].status == super::TurnStatus::Cancelled);
    assert!(chats.delete(&store, "thread-a").await.unwrap());
    assert!(!side_file.exists());
    assert!(super::list(&store).await.unwrap().is_empty());
    assert_eq!(
        store.load_bundle(&parent.id).await.unwrap().messages,
        bundle.messages
    );
    server.abort();
}

#[tokio::test]
async fn stores_side_chats_beside_parent_or_mode_dir_with_side_prefix() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("operon-side-chat-paths-{}", ulid::Ulid::new())));
    let paths = OperonPaths::from_root(&fixture.0);
    bootstrap_operon_dir(&paths).unwrap();
    let store = SessionStore::new(ConfigStore::new(paths.clone()));

    let work_parent = store
        .create_session(CreateSessionRequest {
            mode: SessionMode::Work,
            host: None,
            workspace_dir: None,
            title: None,
            connector_id: None,
        })
        .await
        .unwrap();
    let res_parent = store
        .create_session(CreateSessionRequest {
            mode: SessionMode::Research,
            host: None,
            workspace_dir: None,
            title: None,
            connector_id: None,
        })
        .await
        .unwrap();

    let save_chat =
        |thread_id: &str, session_id: Option<&str>, mode: SessionMode, ts: i64| SavedChat {
            summary: SideChatSummary {
                thread_id: thread_id.into(),
                session_id: session_id.map(str::to_owned),
                mode,
                title: thread_id.into(),
                updated_at_ms: ts,
            },
            parent_context: Some("internal".into()),
            turns: vec![],
        };

    archive::save(
        &store,
        &save_chat("work-thread", Some(&work_parent.id), SessionMode::Work, 1),
    )
    .await
    .unwrap();
    archive::save(
        &store,
        &save_chat("side_prefixed", Some(&work_parent.id), SessionMode::Work, 2),
    )
    .await
    .unwrap();
    archive::save(
        &store,
        &save_chat("res-thread", Some(&res_parent.id), SessionMode::Research, 3),
    )
    .await
    .unwrap();
    archive::save(
        &store,
        &save_chat("standalone-work", None, SessionMode::Work, 4),
    )
    .await
    .unwrap();
    archive::save(
        &store,
        &save_chat("standalone-res", None, SessionMode::Research, 5),
    )
    .await
    .unwrap();

    assert!(
        paths
            .work_sessions_dir()
            .join(&work_parent.id)
            .join("side_work-thread.json")
            .is_file()
    );
    assert!(
        paths
            .work_sessions_dir()
            .join(&work_parent.id)
            .join("side_prefixed.json")
            .is_file()
    );
    assert!(
        !paths
            .work_sessions_dir()
            .join(&work_parent.id)
            .join("side_side_prefixed.json")
            .exists()
    );
    assert!(
        paths
            .research_sessions_dir()
            .join(&res_parent.id)
            .join("side_res-thread.json")
            .is_file()
    );
    assert!(
        paths
            .work_sessions_dir()
            .join("side_standalone-work.json")
            .is_file()
    );
    assert!(
        paths
            .research_sessions_dir()
            .join("side_standalone-res.json")
            .is_file()
    );
    assert!(!paths.root().join("side-chats").exists());

    // A stray copy under the wrong parent directory must be ignored by list and get.
    let stray_path = paths
        .work_sessions_dir()
        .join(&work_parent.id)
        .join("side_res-thread.json");
    std::fs::copy(
        paths
            .research_sessions_dir()
            .join(&res_parent.id)
            .join("side_res-thread.json"),
        &stray_path,
    )
    .unwrap();

    let listed = super::list(&store).await.unwrap();
    let ids: Vec<&str> = listed.iter().map(|c| c.thread_id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "standalone-res",
            "standalone-work",
            "res-thread",
            "side_prefixed",
            "work-thread"
        ]
    );
    let fetched = super::get(&store, "res-thread").await.unwrap();
    assert!(fetched.parent_context.is_none());
    std::fs::remove_file(stray_path).unwrap();

    // Deleting a parent session removes its side chat cleanly.
    store.delete_session(&res_parent.id).await.unwrap();
    assert!(matches!(
        super::get(&store, "res-thread").await,
        Err(OperonError::NotFound(_))
    ));
    assert_eq!(super::list(&store).await.unwrap().len(), 4);

    // Mismatched mode or missing parent must fail before writing anything to disk.
    let chats = SideChats::default();
    let http = ProviderHttpClient::new();
    let mismatch = chats
        .send(
            &store,
            &http,
            SideQuestion {
                thread_id: "bad-mode".into(),
                turn_id: "t1".into(),
                session_id: Some(work_parent.id.clone()),
                mode: SessionMode::Research,
                provider: Some("openai".into()),
                model: Some("gpt-4o".into()),
                reasoning: None,
                context_excerpt: None,
                prompt: "Should fail".into(),
            },
            |_, _| {},
        )
        .await;
    assert!(mismatch.is_err());
    assert!(!paths.research_sessions_dir().join(&work_parent.id).exists());

    let missing = chats
        .send(
            &store,
            &http,
            SideQuestion {
                thread_id: "missing-parent".into(),
                turn_id: "t1".into(),
                session_id: Some("wrk_01NONEXISTENT0000000000000".into()),
                mode: SessionMode::Work,
                provider: Some("openai".into()),
                model: Some("gpt-4o".into()),
                reasoning: None,
                context_excerpt: None,
                prompt: "Should fail".into(),
            },
            |_, _| {},
        )
        .await;
    assert!(missing.is_err());
    assert!(
        !paths
            .work_sessions_dir()
            .join("wrk_01NONEXISTENT0000000000000")
            .exists()
    );
    assert!(!paths.root().join("side-chats").exists());
}
