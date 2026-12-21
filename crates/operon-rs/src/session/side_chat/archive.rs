//! Local Side Chat history. One atomically replaced `side_<id>.json` file per
//! thread sits alongside its parent session bundle (or in the mode's sessions
//! directory when standalone) so the main session transcript and sync index
//! remain independent of sidebar activity.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::config::{atomic::read_json_locked, atomic::write_json_locked, schema::SessionMode};
use crate::error::{OperonError, Result};
use crate::session::store::SessionStore;

const SIDE_PREFIX: &str = "side_";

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

fn file_name(id: &str) -> String {
    if id.starts_with(SIDE_PREFIX) {
        format!("{id}.json")
    } else {
        format!("{SIDE_PREFIX}{id}.json")
    }
}

fn is_side_chat_file_name(name: &str) -> bool {
    name.starts_with(SIDE_PREFIX) && name.ends_with(".json")
}

fn mode_directory(store: &SessionStore, mode: SessionMode) -> PathBuf {
    match mode {
        SessionMode::Research => store.paths().research_sessions_dir(),
        SessionMode::Work => store.paths().work_sessions_dir(),
    }
}

fn file_for_summary(store: &SessionStore, summary: &SideChatSummary) -> Result<PathBuf> {
    super::validate_id(&summary.thread_id)?;
    let dir = if let Some(session_id) = &summary.session_id {
        super::validate_id(session_id)?;
        store.paths().session_dir(session_id, summary.mode, None)
    } else {
        mode_directory(store, summary.mode)
    };
    Ok(dir.join(file_name(&summary.thread_id)))
}

async fn read_side_chat_files_in(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut children = match tokio::fs::read_dir(dir).await {
        Ok(children) => children,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(OperonError::io(dir, error)),
    };
    while let Some(child) = children
        .next_entry()
        .await
        .map_err(|e| OperonError::io(dir, e))?
    {
        let path = child.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_side_chat_file_name(name) {
            continue;
        }
        let file_type = match child.file_type().await {
            Ok(ft) => ft,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(OperonError::io(&path, error)),
        };
        if file_type.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

async fn scan_mode_dir(
    mode_dir: &Path,
    target_file: Option<&str>,
    out: &mut Vec<PathBuf>,
) -> Result<()> {
    let mut children = match tokio::fs::read_dir(mode_dir).await {
        Ok(children) => children,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(OperonError::io(mode_dir, error)),
    };
    while let Some(child) = children
        .next_entry()
        .await
        .map_err(|e| OperonError::io(mode_dir, e))?
    {
        let path = child.path();
        let file_type = match child.file_type().await {
            Ok(ft) => ft,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(OperonError::io(&path, error)),
        };
        if file_type.is_dir() {
            if let Some(target) = target_file {
                let candidate = path.join(target);
                if tokio::fs::metadata(&candidate)
                    .await
                    .is_ok_and(|meta| meta.is_file())
                {
                    out.push(candidate);
                }
            } else {
                read_side_chat_files_in(&path, out).await?;
            }
        } else if file_type.is_file() {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let matches = match target_file {
                Some(target) => name == target,
                None => is_side_chat_file_name(name),
            };
            if matches {
                out.push(path);
            }
        }
    }
    Ok(())
}

async fn collect_paths(store: &SessionStore, target_file: Option<&str>) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for mode in [SessionMode::Work, SessionMode::Research] {
        scan_mode_dir(&mode_directory(store, mode), target_file, &mut paths).await?;
    }
    Ok(paths)
}

async fn load_at(store: &SessionStore, path: &Path) -> Result<Option<SavedChat>> {
    match read_json_locked(store.locks(), path).await {
        Ok(chat) => Ok(Some(chat)),
        Err(OperonError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

async fn locate(store: &SessionStore, id: &str) -> Result<Option<(PathBuf, SavedChat)>> {
    super::validate_id(id)?;
    let target = file_name(id);
    for path in collect_paths(store, Some(&target)).await? {
        match load_at(store, &path).await {
            Ok(Some(chat))
                if chat.summary.thread_id == id
                    && file_for_summary(store, &chat.summary).ok().as_deref()
                        == Some(path.as_path()) =>
            {
                return Ok(Some((path, chat)));
            }
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "Failed to read a saved Side Chat")
            }
            _ => {}
        }
    }
    Ok(None)
}

pub(super) async fn load(store: &SessionStore, id: &str) -> Result<Option<SavedChat>> {
    Ok(locate(store, id).await?.map(|(_, chat)| chat))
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
    write_json_locked(
        store.locks(),
        &file_for_summary(store, &chat.summary)?,
        chat,
    )
    .await
}

pub async fn list(store: &SessionStore) -> Result<Vec<SideChatSummary>> {
    let mut chats = vec![];
    for path in collect_paths(store, None).await? {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        match load_at(store, &path).await {
            Ok(Some(chat))
                if file_name(&chat.summary.thread_id) == name
                    && file_for_summary(store, &chat.summary).ok().as_deref()
                        == Some(path.as_path()) =>
            {
                chats.push(chat.summary);
            }
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "Failed to read a saved Side Chat")
            }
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
    let Some((path, _)) = locate(store, id).await? else {
        return Ok(false);
    };
    let lock = store.locks().lock_for(&path);
    let _guard = lock.lock().await;
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(OperonError::io(&path, error)),
    }
}
