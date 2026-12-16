//! Local Side Chat history. One atomically replaced JSON file per thread keeps
//! the main session transcript and sync index independent of sidebar activity.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::config::{atomic::read_json_locked, atomic::write_json_locked, schema::SessionMode};
use crate::error::{OperonError, Result};
use crate::session::store::SessionStore;

#[derive(Clone, Serialize, Deserialize)]
pub struct SideChatSummary {
    pub thread_id: String,
    pub session_id: Option<String>,
    pub mode: SessionMode,
    pub title: String,
    pub updated_at_ms: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedTurn {
    pub turn_id: String,
    pub prompt: String,
    pub response_markdown: String,
    pub thinking: String,
    #[serde(default)]
    pub thinking_elapsed_secs: Option<u64>,
    pub status: TurnStatus,
    pub created_at_ms: i64,
    pub context_excerpt: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnStatus {
    Completed,
    Cancelled,
    Error,
}

#[derive(Serialize, Deserialize)]
pub struct SavedChat {
    #[serde(flatten)]
    pub summary: SideChatSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) parent_context: Option<String>,
    pub turns: Vec<SavedTurn>,
}

fn directory(store: &SessionStore) -> PathBuf {
    store.paths().root().join("side-chats")
}

fn file(store: &SessionStore, id: &str) -> Result<PathBuf> {
    super::validate_id(id)?;
    Ok(directory(store).join(format!("{id}.json")))
}

pub(super) async fn load(store: &SessionStore, id: &str) -> Result<Option<SavedChat>> {
    let path = file(store, id)?;
    match read_json_locked(store.locks(), &path).await {
        Ok(chat) => Ok(Some(chat)),
        Err(OperonError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

pub async fn get(store: &SessionStore, id: &str) -> Result<SavedChat> {
    let mut chat = load(store, id)
        .await?
        .ok_or_else(|| OperonError::NotFound("Side Chat".into()))?;
    // The parent excerpt is internal provider context, not part of the sidebar response.
    chat.parent_context = None;
    Ok(chat)
}

pub(super) async fn save(store: &SessionStore, chat: &SavedChat) -> Result<()> {
    write_json_locked(store.locks(), &file(store, &chat.summary.thread_id)?, chat).await
}

pub async fn list(store: &SessionStore) -> Result<Vec<SideChatSummary>> {
    let directory = directory(store);
    let mut children = match tokio::fs::read_dir(&directory).await {
        Ok(children) => children,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(OperonError::io(&directory, error)),
    };
    let mut chats = vec![];
    while let Some(child) = children
        .next_entry()
        .await
        .map_err(|e| OperonError::io(&directory, e))?
    {
        let path = child.path();
        let Some(id) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        match load(store, id).await {
            Ok(Some(chat)) if chat.summary.thread_id == id => chats.push(chat.summary),
            Err(error) => tracing::warn!(%error, "Failed to read a saved Side Chat"),
            _ => {}
        }
    }
    chats.sort_by(|left, right| {
        right
            .updated_at_ms
            .cmp(&left.updated_at_ms)
            .then_with(|| left.thread_id.cmp(&right.thread_id))
    });
    Ok(chats)
}

pub(super) async fn remove(store: &SessionStore, id: &str) -> Result<bool> {
    let path = file(store, id)?;
    let lock = store.locks().lock_for(&path);
    let _guard = lock.lock().await;
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(OperonError::io(&path, error)),
    }
}
