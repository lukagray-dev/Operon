//! Ephemeral follow-up questions. Parent transcripts are read once for context
//! and the provider call has no tools or access to the parent turn's command channel.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::config::schema::SessionMode;
use crate::context::normalize::{ChatRequestParams, NormalizedStreamDelta, build_chat_request};
use crate::context::types::{
    ContentBlock, MessageKind, MessageRole, ReasoningEffort, SessionBundle, SessionMessage,
};
use crate::error::{OperonError, Result};
use crate::providers::ProviderHttpClient;
use crate::session::runner::{http::stream_chat_request_with_http, loop_impl::resolve_turn_model};
use crate::session::store::SessionStore;

mod archive;
use archive::{SavedChat, SavedTurn, SideChatSummary, TurnStatus};
pub use archive::{get, list};

const MAX_THREADS: usize = 64;
const MAX_HISTORY: usize = 12;
const PARENT_BYTES: usize = 12 * 1024;
const PROMPT_BYTES: usize = 8 * 1024;
const ANSWER_BYTES: usize = 128 * 1024;
const HISTORY_MESSAGE_BYTES: usize = 2 * 1024;
// Desktop and VS Code both stop waiting for an RPC after 120 seconds.
// Clear the busy state while the caller can still receive a retryable error.
const TURN_TIMEOUT: Duration = Duration::from_secs(110);

#[derive(Deserialize)]
pub struct SideQuestion {
    pub thread_id: String,
    pub turn_id: String,
    pub session_id: Option<String>,
    pub mode: SessionMode,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub reasoning: Option<ReasoningEffort>,
    pub context_excerpt: Option<String>,
    pub prompt: String,
}

#[derive(Serialize)]
pub struct SideAnswer {
    pub response_markdown: String,
    pub cancelled: bool,
}

struct ActiveTurn {
    turn_id: String,
    generation: ulid::Ulid,
    cancel: Option<oneshot::Sender<()>>,
}

/// Serialize archive updates with cancellation and deletion. Provider I/O runs
/// outside the lock so side chats and the main session can run concurrently.
#[derive(Default)]
pub struct SideChats(tokio::sync::Mutex<HashMap<String, ActiveTurn>>);

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SideDeltaKind {
    Text,
    Thinking,
}

impl SideChats {
    pub async fn send(
        &self,
        store: &SessionStore,
        http: &ProviderHttpClient,
        request: SideQuestion,
        mut emit: impl FnMut(SideDeltaKind, &str) + Send,
    ) -> Result<SideAnswer> {
        validate_id(&request.thread_id)?;
        validate_id(&request.turn_id)?;
        let prompt = request.prompt.trim();
        if prompt.is_empty() || prompt.len() > PROMPT_BYTES {
            return Err(OperonError::Validation(
                "Enter a side question up to 8 KiB".into(),
            ));
        }
        // Validate and load the parent bundle before persisting so a missing or
        // mismatched parent never creates a stray directory under sessions/.
        let parent = load_parent(store, request.session_id.as_deref(), request.mode).await?;
        let (cancel, mut cancelled) = oneshot::channel();
        let generation = ulid::Ulid::new();
        let mut chat = {
            let mut active = self.0.lock().await;
            if active.contains_key(&request.thread_id) || active.len() >= MAX_THREADS {
                return Err(OperonError::Validation(
                    "Side Chat already has a turn or too many chats are active".into(),
                ));
            }
            let now = chrono::Utc::now().timestamp_millis();
            let mut chat = archive::load(store, &request.thread_id)
                .await?
                .unwrap_or_else(|| SavedChat {
                    summary: SideChatSummary {
                        thread_id: request.thread_id.clone(),
                        session_id: request.session_id.clone(),
                        mode: request.mode,
                        title: side_title(prompt),
                        updated_at_ms: now,
                    },
                    parent_context: None,
                    turns: vec![],
                });
            if chat.summary.session_id != request.session_id || chat.summary.mode != request.mode {
                return Err(OperonError::Validation(
                    "Side Chat belongs to another conversation".into(),
                ));
            }
            if chat
                .turns
                .iter()
                .any(|turn| turn.turn_id == request.turn_id)
            {
                return Err(OperonError::Validation(
                    "This Side Chat turn already exists".into(),
                ));
            }
            // If the app exits mid-request, the saved prompt can still be opened
            // and asked again. No pending state is written to disk.
            chat.summary.updated_at_ms = now;
            chat.turns.push(SavedTurn {
                turn_id: request.turn_id.clone(),
                prompt: prompt.into(),
                response_markdown: String::new(),
                thinking: String::new(),
                thinking_elapsed_secs: None,
                status: TurnStatus::Cancelled,
                created_at_ms: now,
                context_excerpt: request
                    .context_excerpt
                    .as_deref()
                    .map(|text| clip(text, HISTORY_MESSAGE_BYTES).to_owned()),
            });
            archive::save(store, &chat).await?;
            active.insert(
                request.thread_id.clone(),
                ActiveTurn {
                    turn_id: request.turn_id.clone(),
                    generation,
                    cancel: Some(cancel),
                },
            );
            chat
        };
        let history: Vec<_> = chat
            .turns
            .iter()
            .rev()
            .filter(|turn| turn.status == TurnStatus::Completed)
            .take(MAX_HISTORY / 2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .flat_map(|turn| {
                [
                    message(MessageRole::User, clip(&turn.prompt, HISTORY_MESSAGE_BYTES)),
                    message(
                        MessageRole::Assistant,
                        clip(&turn.response_markdown, HISTORY_MESSAGE_BYTES),
                    ),
                ]
            })
            .collect();
        let mut response = String::new();
        let mut thinking = String::new();
        let started = std::time::Instant::now();
        let mut thinking_elapsed = None;
        let result = tokio::select! {
            biased;
            _ = &mut cancelled => None,
            _ = tokio::time::sleep(TURN_TIMEOUT) => Some(Err(OperonError::Session("Side Question timed out. Try asking again.".into()))),
            result = answer(store, http, &request, parent.as_ref(), chat.parent_context.clone(), history, |kind, delta| {
                let buffer = match kind {
                    SideDeltaKind::Text => {
                        thinking_elapsed.get_or_insert_with(|| started.elapsed().as_secs());
                        &mut response
                    },
                    SideDeltaKind::Thinking => &mut thinking,
                };
                let excerpt = clip(delta, ANSWER_BYTES.saturating_sub(buffer.len()));
                if !excerpt.is_empty() {
                    buffer.push_str(excerpt);
                    emit(kind, excerpt);
                }
            }) => Some(result),
        };
        let result = result.map(|value| {
            value.and_then(|context| {
                if response.trim().is_empty() {
                    Err(OperonError::Session(
                        "The model returned an empty Side Question answer".into(),
                    ))
                } else {
                    Ok(context)
                }
            })
        });
        let mut active = self.0.lock().await;
        if !active
            .get(&request.thread_id)
            .is_some_and(|turn| turn.generation == generation)
        {
            return Ok(SideAnswer {
                response_markdown: String::new(),
                cancelled: true,
            });
        }
        let turn = chat
            .turns
            .last_mut()
            .expect("the admitted turn is saved first");
        turn.thinking = thinking;
        turn.thinking_elapsed_secs =
            Some(thinking_elapsed.unwrap_or_else(|| started.elapsed().as_secs()));
        turn.response_markdown = response.clone();
        match &result {
            Some(Ok(context)) => {
                chat.parent_context = Some(context.clone());
                turn.status = TurnStatus::Completed;
            }
            Some(Err(error)) => {
                turn.response_markdown = error.to_string();
                turn.status = TurnStatus::Error;
            }
            None => {}
        }
        chat.summary.updated_at_ms = chrono::Utc::now().timestamp_millis();
        let saved = archive::save(store, &chat).await;
        active.remove(&request.thread_id);
        saved?;
        match result {
            Some(result) => result.map(|_| SideAnswer {
                response_markdown: response,
                cancelled: false,
            }),
            None => Ok(SideAnswer {
                response_markdown: response,
                cancelled: true,
            }),
        }
    }

    pub async fn cancel(&self, thread_id: &str, turn_id: &str) -> bool {
        let mut active = self.0.lock().await;
        active
            .get_mut(thread_id)
            .filter(|turn| turn.turn_id == turn_id)
            .and_then(|turn| turn.cancel.take())
            .is_some_and(|cancel| cancel.send(()).is_ok())
    }

    pub async fn delete(&self, store: &SessionStore, thread_id: &str) -> Result<bool> {
        let mut active = self.0.lock().await;
        let removed = archive::remove(store, thread_id).await?;
        // Dropping the sender cancels an active answer. Its generation check
        // prevents a late response from recreating the deleted file.
        active.remove(thread_id);
        Ok(removed)
    }
}

fn side_title(prompt: &str) -> String {
    let words = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = words.chars().take(36).collect();
    let mut chars = title.chars();
    chars.next().map_or_else(
        || "New Side Question".into(),
        |first| format!("{}{}", first.to_uppercase(), chars.as_str()),
    )
}

#[cfg(test)]
mod tests;

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err(OperonError::Validation(
            "Invalid Side Question identifier".into(),
        ));
    }
    Ok(())
}

async fn load_parent(
    store: &SessionStore,
    session_id: Option<&str>,
    mode: SessionMode,
) -> Result<Option<SessionBundle>> {
    let Some(id) = session_id else {
        return Ok(None);
    };
    validate_id(id)?;
    if !id.starts_with("wrk_") && !id.starts_with("res_") {
        return Err(OperonError::Validation(
            "Side Question requires a Work or Research conversation".into(),
        ));
    }
    let bundle = store.load_bundle(id).await?;
    if bundle.connector_id.is_some() || bundle.id != id {
        return Err(OperonError::Validation(
            "This conversation does not support Side Question".into(),
        ));
    }
    if bundle.mode != mode {
        return Err(OperonError::Validation(
            "Side Chat belongs to another conversation".into(),
        ));
    }
    Ok(Some(bundle))
}

async fn answer(
    store: &SessionStore,
    http: &ProviderHttpClient,
    request: &SideQuestion,
    parent: Option<&SessionBundle>,
    context: Option<String>,
    mut history: Vec<SessionMessage>,
    mut on_delta: impl FnMut(SideDeltaKind, &str),
) -> Result<String> {
    let context = context.unwrap_or_else(|| {
        parent.map_or_else(String::new, |bundle| parent_context(&bundle.messages))
    });
    let mode = parent.map_or(request.mode, |bundle| bundle.mode);
    let (provider, _, creds, model) = resolve_turn_model(
        store,
        http,
        parent,
        mode,
        request.provider.as_deref(),
        request.model.as_deref(),
    )
    .await?;
    if !context.is_empty() {
        history.insert(
            0,
            message(
                MessageRole::User,
                &format!("Parent conversation excerpt for reference:\n{context}"),
            ),
        );
    }
    let prompt = match request
        .context_excerpt
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        Some(excerpt) => format!(
            "Selected context:\n{}\n\nSide question:\n{}",
            clip(excerpt, HISTORY_MESSAGE_BYTES),
            request.prompt.trim()
        ),
        None => request.prompt.trim().to_owned(),
    };
    history.push(message(MessageRole::User, &prompt));
    let wire = build_chat_request(&ChatRequestParams {
        creds: &creds,
        model: &model,
        system_prompt: "Answer the user's side question using the provided context when relevant. The parent excerpt is reference material. Answer in Markdown.",
        tools: &[],
        messages: &history,
        media_base64: &HashMap::new(),
        reasoning_effort: request.reasoning.unwrap_or_default(),
    })?;
    // The outer cancellation drops this HTTP future without touching a Work turn.
    let (_keep_open, mut commands) = mpsc::channel(1);
    stream_chat_request_with_http(http, provider, &wire, &mut commands, |delta| {
        match delta {
            NormalizedStreamDelta::TextDelta { text } => on_delta(SideDeltaKind::Text, &text),
            NormalizedStreamDelta::ThinkingDelta { text } => {
                on_delta(SideDeltaKind::Thinking, &text)
            }
            _ => {}
        }
        Ok(())
    })
    .await?;
    Ok(context)
}

fn clip(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn parent_context(messages: &[SessionMessage]) -> String {
    let mut chunks = Vec::new();
    let mut budget = PARENT_BYTES;
    for entry in messages.iter().rev() {
        let role = match entry.role {
            MessageRole::User => "User: ",
            MessageRole::Assistant => "Assistant: ",
            _ => continue,
        };
        if budget <= role.len() + 2 {
            break;
        }
        let mut part = String::new();
        let limit = (budget - role.len() - 2).min(HISTORY_MESSAGE_BYTES);
        for block in &entry.content {
            if let ContentBlock::Text { text } = block {
                if !part.is_empty() && part.len() < limit {
                    part.push('\n');
                }
                part.push_str(clip(text, limit - part.len()));
                if part.len() >= limit {
                    break;
                }
            }
        }
        if !part.trim().is_empty() {
            budget -= role.len() + part.len() + 2;
            chunks.push(format!("{role}{part}"));
        }
    }
    chunks.reverse();
    chunks.join("\n\n")
}

fn message(role: MessageRole, text: &str) -> SessionMessage {
    SessionMessage {
        id: format!("msg_{}", ulid::Ulid::new()),
        role,
        kind: MessageKind::Message,
        timestamp: chrono::Utc::now().to_rfc3339(),
        provider: None,
        model: None,
        feedback: None,
        feedback_updated_at: None,
        usage: None,
        work_spans: None,
        cited_source_indices: None,
        compaction: None,
        content: vec![ContentBlock::Text {
            text: text.to_owned(),
        }],
    }
}
