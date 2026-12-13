//! `SessionRunner` orchestrating the turn loop across Work, Connector, and AI Research sessions.
//!
//! How it connects:
//! - Receives user prompts and `SessionCommand`s from `operon-bridge` (and later `mcp::inbound` / `cron`).
//! - Emits `SessionEvent`s over `events::session`.

pub mod citations;
pub mod commands;
pub mod compaction;
pub mod http;
pub mod loop_impl;
pub mod prompt;
pub mod subagent;
pub mod tool_dispatch;
pub mod work_spans;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::context::types::ReasoningEffort;
use crate::events::{SessionCommand, SessionEvent};
use crate::providers::ProviderHttpClient;
use crate::session::store::SessionStore;

/// Attachment payload supplied by `session.send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnAttachment {
    /// Original filename.
    pub filename: String,
    /// MIME type (`image/png`, `text/plain`, etc.).
    pub mime_type: String,
    /// Client-reported byte size.
    pub size_bytes: u64,
    /// Optional base64-encoded file bytes.
    #[serde(default)]
    pub data_base64: Option<String>,
}

/// Parameters required to start a `SessionRunner` turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnRequest {
    /// Target session ID (`res_`, `wrk_`, `chn_`).
    pub session_id: String,
    /// User prompt text.
    pub text: String,
    /// Uploaded attachments.
    pub attachments: Vec<TurnAttachment>,
    /// Optional provider override from UI footer.
    pub provider: Option<String>,
    /// Optional model override from UI footer.
    pub model: Option<String>,
    /// Requested reasoning effort.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Whether auto-approve is enabled for Step 4 `"ask"` tools.
    pub auto_approve: Option<bool>,
    /// Optional explicit Plan mode toggle (in addition to leading `/plan` prompt command).
    pub plan_mode: Option<bool>,
}

/// Stateless runner facade spawning isolated async session turn tasks.
#[derive(Debug, Clone)]
pub struct SessionRunner {
    store: SessionStore,
    http: ProviderHttpClient,
}

impl SessionRunner {
    /// Creates a [`SessionRunner`] backed by `store` and a pooled [`ProviderHttpClient`].
    #[must_use]
    pub fn new(store: SessionStore, http: ProviderHttpClient) -> Self {
        Self { store, http }
    }

    /// Spawns a streaming turn on Tokio, returning `(event_rx, cmd_tx, task_handle)`.
    #[must_use]
    pub fn spawn_turn(
        &self,
        req: TurnRequest,
    ) -> (
        mpsc::Receiver<SessionEvent>,
        mpsc::Sender<SessionCommand>,
        JoinHandle<()>,
    ) {
        let (event_tx, event_rx) = mpsc::channel(128);
        let (cmd_tx, cmd_rx) = mpsc::channel(32);
        let store = self.store.clone();
        let http = self.http.clone();

        let handle = tokio::spawn(async move {
            loop_impl::execute_turn(&store, &http, req, event_tx, cmd_rx).await;
        });

        (event_rx, cmd_tx, handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::{HostKind, SessionMode};
    use crate::config::{ConfigStore, OperonPaths, bootstrap_operon_dir};
    use crate::providers::SecretString;
    use crate::session::store::CreateSessionRequest;
    use std::fs;
    use std::path::PathBuf;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use uuid::Uuid;

    struct TempRunnerEnv {
        dir: PathBuf,
        store: SessionStore,
    }
    impl TempRunnerEnv {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-run-{label}-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&dir);
            bootstrap_operon_dir(&paths).unwrap();
            Self {
                dir,
                store: SessionStore::new(ConfigStore::new(paths)),
            }
        }
    }
    impl Drop for TempRunnerEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    async fn spawn_mock_sse_server(chunks: Vec<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let chunks_owned = chunks.clone();
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0_usize;
                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if header_end.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let hend = pos + 4;
                            header_end = Some(hend);
                            let head_str = String::from_utf8_lossy(&raw[..hend]);
                            for line in head_str.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(hend) = header_end
                            && raw.len() >= hend + content_len
                        {
                            break;
                        }
                    }
                    let req_head = String::from_utf8_lossy(&raw);
                    if req_head.starts_with("GET ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                            .await;
                        return;
                    }
                    let body = chunks_owned.join("");
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        format!("http://{addr}/v1")
    }

    #[tokio::test]
    async fn streams_openai_compat_turn_with_thinking_usage_and_persistence() {
        let env = TempRunnerEnv::new("sse");
        let base_url = spawn_mock_sse_server(vec![
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Analyzing...\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Operon!\"}}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":777,\"completion_tokens\":14}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        let mut profile = env.store.config().load_profile_raw().await.unwrap();
        let entry = profile.providers.get_mut("openai").unwrap();
        entry.api_key = SecretString::new("sk-test-local");
        entry.base_url = base_url;
        entry.enabled = true;
        profile.defaults.work_provider = "openai".into();
        profile.defaults.work_model = "gpt-4o".into();
        env.store.config().save_profile(profile).await.unwrap();

        let created = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Work,
                host: Some(HostKind::Desktop),
                workspace_dir: None,
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();

        let runner = SessionRunner::new(env.store.clone(), ProviderHttpClient::new());
        let (mut ev_rx, _cmd_tx, handle) = runner.spawn_turn(TurnRequest {
            session_id: created.id.clone(),
            text: "Say hello".into(),
            attachments: vec![],
            provider: Some("openai".into()),
            model: Some("gpt-4o".into()),
            reasoning_effort: Some(ReasoningEffort::Medium),
            auto_approve: Some(false),
            plan_mode: None,
        });

        let mut events = Vec::new();
        while let Some(ev) = ev_rx.recv().await {
            events.push(ev);
        }
        handle.await.unwrap();

        assert!(events.iter().any(|e| matches!(e, SessionEvent::ThinkingDelta { .. })));
        assert!(events.iter().any(|e| matches!(e, SessionEvent::WorkSpanClosed { .. })));
        assert!(events.iter().any(|e| matches!(e, SessionEvent::TextDelta { .. })));
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::TokenUsageUpdated {
                input_tokens: 777,
                output_tokens: 14,
                ..
            }
        )));
        assert!(events.iter().any(|e| matches!(e, SessionEvent::Done)));

        let reloaded = env.store.load_bundle(&created.id).await.unwrap();
        assert_eq!(reloaded.title, "Say hello");
        assert_eq!(reloaded.context.last_input_tokens, 777);
        assert_eq!(reloaded.messages.len(), 3); // turn_timestamp + user + assistant
    }

    #[tokio::test]
    async fn cancels_slow_stream_cleanly_on_session_command_cancel() {
        let env = TempRunnerEnv::new("cancel");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0_u8; 4096];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                    .await;
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            }
        });

        let mut profile = env.store.config().load_profile_raw().await.unwrap();
        let entry = profile.providers.get_mut("openai").unwrap();
        entry.api_key = SecretString::new("sk-test-local");
        entry.base_url = format!("http://{addr}/v1");
        entry.enabled = true;
        env.store.config().save_profile(profile).await.unwrap();

        let created = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Work,
                host: Some(HostKind::Desktop),
                workspace_dir: None,
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();

        let runner = SessionRunner::new(env.store.clone(), ProviderHttpClient::new());
        let (mut ev_rx, cmd_tx, handle) = runner.spawn_turn(TurnRequest {
            session_id: created.id.clone(),
            text: "Wait forever".into(),
            attachments: vec![],
            provider: Some("openai".into()),
            model: Some("gpt-4o".into()),
            reasoning_effort: None,
            auto_approve: None,
            plan_mode: None,
        });

        // Wait until the stream opens (`WorkSpanTick`), then cancel immediately.
        let _ = ev_rx.recv().await;
        cmd_tx.send(SessionCommand::Cancel).await.unwrap();

        let mut saw_cancelled = false;
        while let Some(ev) = ev_rx.recv().await {
            if matches!(ev, SessionEvent::Cancelled) {
                saw_cancelled = true;
            }
        }
        handle.await.unwrap();
        assert!(saw_cancelled);
    }

    #[tokio::test]
    async fn triggers_sliding_compaction_and_bpe_fallback_when_provider_omits_usage() {
        let env = TempRunnerEnv::new("compact-bpe");
        // Provider returns SSE without `usage` so `bpe-openai` fallback kicks in, and also
        // answers the compaction summary call cleanly.
        let base_url = spawn_mock_sse_server(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"Compacted continuation summary.\"}}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        let mut profile = env.store.config().load_profile_raw().await.unwrap();
        let entry = profile.providers.get_mut("openai").unwrap();
        entry.api_key = SecretString::new("sk-test-local");
        entry.base_url = base_url;
        entry.enabled = true;
        env.store.config().save_profile(profile).await.unwrap();

        let created = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Work,
                host: Some(HostKind::Desktop),
                workspace_dir: None,
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();

        // Seed prior messages and set `last_input_tokens` near the 95% ceiling of `gpt-4o` (128k).
        let mut bundle = env.store.load_bundle(&created.id).await.unwrap();
        bundle.messages.push(crate::context::types::SessionMessage {
            id: "m_u1".into(),
            role: crate::context::types::MessageRole::User,
            kind: crate::context::types::MessageKind::Message,
            timestamp: "2026-12-09T10:00:00Z".into(),
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content: vec![crate::context::types::ContentBlock::Text {
                text: "Initial goal".into(),
            }],
        });
        bundle.messages.push(crate::context::types::SessionMessage {
            id: "m_a1".into(),
            role: crate::context::types::MessageRole::Assistant,
            kind: crate::context::types::MessageKind::Message,
            timestamp: "2026-12-09T10:00:01Z".into(),
            provider: Some("openai".into()),
            model: Some("gpt-4o".into()),
            feedback: None,
            feedback_updated_at: None,
            usage: Some(crate::context::types::MessageUsage {
                input_tokens: 123_000,
                output_tokens: 1_000,
            }),
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content: vec![crate::context::types::ContentBlock::Text {
                text: "Initial reply".into(),
            }],
        });
        bundle.context.last_input_tokens = 123_000;
        env.store.save_bundle_and_sync_index(&bundle).await.unwrap();

        let runner = SessionRunner::new(env.store.clone(), ProviderHttpClient::new());
        let (mut ev_rx, _cmd_tx, handle) = runner.spawn_turn(TurnRequest {
            session_id: created.id.clone(),
            text: "Continue next phase".into(),
            attachments: vec![],
            provider: Some("openai".into()),
            model: Some("gpt-4o".into()),
            reasoning_effort: Some(ReasoningEffort::Off),
            auto_approve: Some(false),
            plan_mode: None,
        });

        let mut events = Vec::new();
        while let Some(ev) = ev_rx.recv().await {
            events.push(ev);
        }
        handle.await.unwrap();

        assert!(events.iter().any(|e| matches!(e, SessionEvent::CompactionStarted { .. })));
        assert!(events.iter().any(|e| matches!(e, SessionEvent::CompactionOccurred { .. })));
        // Provider omitted `usage`, so `bpe-openai` fallback populated non-zero input/output tokens.
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::TokenUsageUpdated {
                input_tokens,
                output_tokens,
                ..
            } if *input_tokens > 0 && *output_tokens > 0
        )));

        let reloaded = env.store.load_bundle(&created.id).await.unwrap();
        assert!(reloaded.context.active_from_message_index > 0);
        assert!(reloaded
            .messages
            .iter()
            .any(|m| m.kind == crate::context::types::MessageKind::Compaction));
    }

    async fn spawn_sequential_mock_sse_server(responses: Vec<&'static str>) -> String {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let counter = std::sync::Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let responses_ref = responses.clone();
                let counter_ref = std::sync::Arc::clone(&counter);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut tmp = [0_u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0_usize;
                    loop {
                        let n = sock.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&tmp[..n]);
                        if header_end.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let hend = pos + 4;
                            header_end = Some(hend);
                            let head_str = String::from_utf8_lossy(&raw[..hend]);
                            for line in head_str.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(hend) = header_end
                            && raw.len() >= hend + content_len
                        {
                            break;
                        }
                    }
                    let req_head = String::from_utf8_lossy(&raw);
                    if req_head.starts_with("GET ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                            .await;
                        return;
                    }
                    let idx = counter_ref.fetch_add(1, Ordering::SeqCst);
                    let body = responses_ref
                        .get(idx)
                        .copied()
                        .or_else(|| responses_ref.last().copied())
                        .unwrap_or("data: [DONE]\n\n");
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        format!("http://{addr}/v1")
    }

    #[tokio::test]
    async fn research_turn_suspends_on_ask_question_resumes_and_validates_citations() {
        let env = TempRunnerEnv::new("research-ask");
        // 1st LLM response calls `ask_question`; 2nd calls `web_fetch` on blocked SSRF URL
        // to test 3-part error recovery in the loop; 3rd outputs final Markdown with `[[1]]` + `[[99]]`.
        let base_url = spawn_sequential_mock_sse_server(vec![
            concat!(
                "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Need scope clarification.\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_ask_1\",\"type\":\"function\",\"function\":{\"name\":\"ask_question\",\"arguments\":\"{\\\"question\\\":\\\"Which target?\\\",\\\"options\\\":[\\\"Desktop\\\",\\\"Mobile\\\"]}\"}}]}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":300,\"completion_tokens\":20}}\n\n",
                "data: [DONE]\n\n"
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_fetch_1\",\"type\":\"function\",\"function\":{\"name\":\"web_fetch\",\"arguments\":\"{\\\"url\\\":\\\"http://127.0.0.1:8080/secret\\\"}\"}}]}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":450,\"completion_tokens\":25}}\n\n",
                "data: [DONE]\n\n"
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Confirmed Mobile target [[1]] and ignored bogus [[99]].\"}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":600,\"completion_tokens\":30}}\n\n",
                "data: [DONE]\n\n"
            ),
        ])
        .await;

        let mut profile = env.store.config().load_profile_raw().await.unwrap();
        let entry = profile.providers.get_mut("openai").unwrap();
        entry.api_key = SecretString::new("sk-test-local");
        entry.base_url = base_url;
        entry.enabled = true;
        profile.defaults.research_provider = "openai".into();
        profile.defaults.research_model = "gpt-4o".into();
        env.store.config().save_profile(profile).await.unwrap();

        let created = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Research,
                host: Some(HostKind::Mobile),
                workspace_dir: None,
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();

        // Seed source [1] so we can verify valid `[[1]]` persists while hallucinated `[[99]]` is stripped.
        let mut seeded = env.store.load_bundle(&created.id).await.unwrap();
        assert_eq!(
            seeded
                .initial_snapshot
                .as_ref()
                .unwrap()
                .loaded_tools
                .len(),
            3
        );
        seeded.sources = Some(vec![crate::context::types::SourceEntry {
            index: 1,
            title: "Mobile Guide".into(),
            url: "https://example.org/mobile".into(),
            domain: Some("example.org".into()),
            snippet: Some("Mobile architecture".into()),
            favicon_url: Some("https://example.org/favicon.ico".into()),
            fetched_full_text: Some(true),
        }]);
        env.store.save_bundle_and_sync_index(&seeded).await.unwrap();

        let runner = SessionRunner::new(env.store.clone(), ProviderHttpClient::new());
        let (mut ev_rx, cmd_tx, handle) = runner.spawn_turn(TurnRequest {
            session_id: created.id.clone(),
            text: "Compare mobile options".into(),
            attachments: vec![],
            provider: Some("openai".into()),
            model: Some("gpt-4o".into()),
            reasoning_effort: Some(ReasoningEffort::Medium),
            auto_approve: Some(false),
            plan_mode: None,
        });

        let mut events = Vec::new();
        while let Some(ev) = ev_rx.recv().await {
            if let SessionEvent::AskQuestion {
                ref request_id,
                ref options,
                ..
            } = ev
            {
                assert_eq!(options, &vec!["Desktop".to_string(), "Mobile".to_string()]);
                cmd_tx
                    .send(SessionCommand::AskResponse {
                        request_id: request_id.clone(),
                        answer: "Mobile".into(),
                    })
                    .await
                    .unwrap();
            }
            events.push(ev);
        }
        handle.await.unwrap();

        // `ask_question` must NOT emit ToolCallStart (it renders as an AskCard instead).
        assert!(!events.iter().any(|e| matches!(
            e,
            SessionEvent::ToolCallStart { name, .. } if name == "ask_question"
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::ToolCallResult { name, is_error: true, .. } if name == "web_fetch"
        )));
        assert!(events.iter().any(|e| matches!(e, SessionEvent::Done)));

        let reloaded = env.store.load_bundle(&created.id).await.unwrap();
        let last = reloaded.messages.last().unwrap();
        assert_eq!(last.cited_source_indices, Some(vec![1]));
        match &last.content[0] {
            crate::context::types::ContentBlock::Text { text } => {
                assert!(text.contains("[[1]]"));
                assert!(!text.contains("[[99]]"));
            }
            other => panic!("expected final text block, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn work_turn_runs_oob_prompt_edit_plan_todos_and_subagent() {
        let env = TempRunnerEnv::new("work-phase5");
        let ext_ws = env.dir.join("external_project");
        fs::create_dir_all(&ext_ws).unwrap();
        fs::write(ext_ws.join("app.rs"), "fn port() -> u16 { 3000 }\n").unwrap();

        // Sequence of mock SSE responses:
        // 1) Parent: read_files on external file (triggers OutOfBoundsDirPrompt + ApprovalRequired)
        // 2) Parent: edit_file + create_plan + todo_create
        // 3) Parent: subagent call
        // 4) Subagent child: todo_list -> 5) Subagent child final reply
        // 6) Parent final reply
        let base_url = spawn_sequential_mock_sse_server(vec![
            concat!(
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_read\",\"type\":\"function\",\"function\":{\"name\":\"read_files\",\"arguments\":\"{\\\"paths\\\":[\\\"app.rs\\\"]}\"}}]}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":200,\"completion_tokens\":20}}\n\n",
                "data: [DONE]\n\n"
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_edit\",\"type\":\"function\",\"function\":{\"name\":\"edit_file\",\"arguments\":\"{\\\"operations\\\":[{\\\"path\\\":\\\"app.rs\\\",\\\"edits\\\":[{\\\"old_string\\\":\\\"fn port() -> u16 { 3000 }\\\",\\\"new_string\\\":\\\"fn port() -> u16 { 8080 }\\\"}]}]}\"}},{\"index\":1,\"id\":\"call_plan\",\"type\":\"function\",\"function\":{\"name\":\"create_plan\",\"arguments\":\"{\\\"title\\\":\\\"Port Update\\\",\\\"content\\\":\\\"# Plan\\\\n- Update port to 8080\\\"}\"}},{\"index\":2,\"id\":\"call_todo\",\"type\":\"function\",\"function\":{\"name\":\"todo_create\",\"arguments\":\"{\\\"items\\\":[\\\"Change port to 8080\\\"]}\"}}]}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":350,\"completion_tokens\":30}}\n\n",
                "data: [DONE]\n\n"
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_sub\",\"type\":\"function\",\"function\":{\"name\":\"subagent\",\"arguments\":\"{\\\"title\\\":\\\"Check todos\\\",\\\"task\\\":\\\"List todos and summarize.\\\"}\"}}]}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":420,\"completion_tokens\":25}}\n\n",
                "data: [DONE]\n\n"
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_sub_todo\",\"type\":\"function\",\"function\":{\"name\":\"todo_list\",\"arguments\":\"{}\"}}]}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":10}}\n\n",
                "data: [DONE]\n\n"
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Subagent verified empty child todos.\"}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":120,\"completion_tokens\":12}}\n\n",
                "data: [DONE]\n\n"
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Port updated to 8080 and plan created.\"}}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":500,\"completion_tokens\":20}}\n\n",
                "data: [DONE]\n\n"
            ),
        ])
        .await;

        let mut profile = env.store.config().load_profile_raw().await.unwrap();
        let entry = profile.providers.get_mut("openai").unwrap();
        entry.api_key = SecretString::new("sk-work-test");
        entry.base_url = base_url;
        entry.enabled = true;
        profile.defaults.work_provider = "openai".into();
        profile.defaults.work_model = "gpt-4o".into();
        env.store.config().save_profile(profile).await.unwrap();

        // Set fs_tools = allow_all after allowlisting so second step doesn't need extra prompts,
        // while keeping read_files as ask initially via default ask_all on first OOB check.
        let mut perms = env.store.config().load_permissions().await.unwrap();
        perms.fs_tools.mode = crate::config::schema::PermissionGroupMode::Custom;
        perms
            .fs_tools
            .tools
            .insert("read_files".into(), crate::config::schema::PermissionPolicyDecision::Ask);
        perms
            .fs_tools
            .tools
            .insert("edit_file".into(), crate::config::schema::PermissionPolicyDecision::Allow);
        perms
            .global_tools
            .tools
            .insert("subagent".into(), crate::config::schema::PermissionPolicyDecision::Allow);
        perms.global_tools.mode = crate::config::schema::PermissionGroupMode::Custom;
        env.store.config().save_permissions(perms).await.unwrap();

        let created = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Work,
                host: Some(HostKind::Desktop),
                workspace_dir: Some(ext_ws.to_string_lossy().into_owned()),
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();

        let runner = SessionRunner::new(env.store.clone(), ProviderHttpClient::new());
        let (mut ev_rx, cmd_tx, handle) = runner.spawn_turn(TurnRequest {
            session_id: created.id.clone(),
            text: "/plan Update port to 8080".into(),
            attachments: vec![],
            provider: Some("openai".into()),
            model: Some("gpt-4o".into()),
            reasoning_effort: Some(ReasoningEffort::Medium),
            auto_approve: Some(false),
            plan_mode: None,
        });

        let mut saw_oob = false;
        let mut saw_ask_approval = false;
        let mut spawned_sub_id: Option<String> = None;
        let mut saw_sub_completed = false;
        let mut saw_done = false;

        while let Some(ev) = ev_rx.recv().await {
            match &ev {
                SessionEvent::OutOfBoundsDirPrompt { request_id, .. } => {
                    saw_oob = true;
                    cmd_tx
                        .send(SessionCommand::AllowAndAddDirectory {
                            request_id: request_id.clone(),
                        })
                        .await
                        .unwrap();
                }
                SessionEvent::ApprovalRequired { request_id, tool, .. } => {
                    assert_eq!(tool, "read_files");
                    saw_ask_approval = true;
                    cmd_tx
                        .send(SessionCommand::Approve {
                            request_id: request_id.clone(),
                        })
                        .await
                        .unwrap();
                }
                SessionEvent::SubagentSpawned {
                    subagent_session_id,
                    ..
                } => {
                    spawned_sub_id = Some(subagent_session_id.clone());
                }
                SessionEvent::SubagentCompleted { .. } => {
                    saw_sub_completed = true;
                }
                SessionEvent::Done => {
                    saw_done = true;
                }
                _ => {}
            }
        }
        handle.await.unwrap();

        assert!(saw_oob);
        assert!(saw_ask_approval);
        assert!(saw_sub_completed);
        assert!(saw_done);

        // File was edited, plan file exists, and permissions.json persisted the external folder.
        assert_eq!(
            fs::read_to_string(ext_ws.join("app.rs")).unwrap(),
            "fn port() -> u16 { 8080 }\n"
        );
        assert!(ext_ws.join(".operon").join("port-update.md").is_file());

        let updated_perms = env.store.config().load_permissions().await.unwrap();
        let canon_ext = fs::canonicalize(&ext_ws).unwrap();
        assert!(
            updated_perms
                .allowed_directories
                .iter()
                .any(|d| d == &canon_ext.to_string_lossy())
        );

        let parent_bundle = env.store.load_bundle(&created.id).await.unwrap();
        assert_eq!(parent_bundle.todos.as_ref().map(|t| t.len()), Some(1));

        // Subagent bundle was saved on disk with `subagent` stripped from its `loaded_tools`.
        let sub_id = spawned_sub_id.expect("subagent session id");
        let sub_bundle = env.store.load_bundle(&sub_id).await.unwrap();
        assert_eq!(sub_bundle.parent_session_id.as_deref(), Some(created.id.as_str()));
        let sub_tools = &sub_bundle.initial_snapshot.unwrap().loaded_tools;
        assert!(!sub_tools.iter().any(|t| t.name == "subagent"));
    }
}
