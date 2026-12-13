//! Session-scoped `.media` attachment persistence (`med_<ULID>.media`), base64 loading,
//! copy-on-fork, and orphan pruning on rollback.
//!
//! What this file does:
//! - Decodes base64 attachments uploaded via `session.send` and writes them atomically
//!   as `<session-dir>/med_<ULID>.media` (capped at 20 MiB per file).
//! - Reads referenced `.media` files back into base64 for multimodal LLM adapters.
//! - Copies referenced `.media` files during `session.fork` and deletes unreferenced `.media`
//!   files during `session.rollback`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ulid::Ulid;

use crate::config::atomic::{PathLockRegistry, write_bytes_locked};
use crate::context::types::{ContentBlock, SessionMessage};
use crate::error::{OperonError, Result};

/// Maximum decoded binary attachment size (`20 MiB`).
pub const MAX_MEDIA_ATTACHMENT_BYTES: usize = 20 * 1024 * 1024;

/// Resolves the path `<session_dir>/<media_id>.media` safely after validating `media_id`.
pub fn resolve_media_path(session_dir: &Path, media_id: &str) -> Result<PathBuf> {
    let trimmed = media_id.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with("med_")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err(OperonError::Validation(format!(
            "invalid media_id: '{media_id}'"
        )));
    }
    Ok(session_dir.join(format!("{trimmed}.media")))
}

/// Decodes `data_base64` and atomically persists `<session_dir>/med_<ULID>.media`.
/// Returns a canonical [`ContentBlock::MediaRef`] pointing to the saved file.
pub async fn save_media_attachment(
    locks: &PathLockRegistry,
    session_dir: &Path,
    filename: &str,
    mime_type: &str,
    data_base64: &str,
) -> Result<ContentBlock> {
    let bytes = STANDARD
        .decode(data_base64.trim())
        .map_err(|err| OperonError::Validation(format!("invalid base64 attachment '{filename}': {err}")))?;

    save_media_bytes(locks, session_dir, filename, mime_type, bytes).await
}

/// Validates byte size (`<= 20 MiB`) and atomically persists raw `bytes` as
/// `<session_dir>/med_<ULID>.media`, returning [`ContentBlock::MediaRef`].
pub async fn save_media_bytes(
    locks: &PathLockRegistry,
    session_dir: &Path,
    filename: &str,
    mime_type: &str,
    bytes: Vec<u8>,
) -> Result<ContentBlock> {
    if bytes.len() > MAX_MEDIA_ATTACHMENT_BYTES {
        return Err(OperonError::Validation(format!(
            "attachment '{}' exceeds 20 MiB limit ({} bytes)",
            filename,
            bytes.len()
        )));
    }

    let media_id = format!("med_{}", Ulid::new());
    let path = resolve_media_path(session_dir, &media_id)?;
    let size_bytes = bytes.len() as u64;
    write_bytes_locked(locks, &path, bytes).await?;

    Ok(ContentBlock::MediaRef {
        media_id,
        mime_type: if mime_type.trim().is_empty() {
            "application/octet-stream".to_string()
        } else {
            mime_type.trim().to_string()
        },
        filename: if filename.trim().is_empty() {
            "attachment".to_string()
        } else {
            filename.trim().to_string()
        },
        size_bytes,
    })
}

/// Collects every `media_id` referenced by `messages`.
#[must_use]
pub fn collect_referenced_media_ids(messages: &[SessionMessage]) -> HashSet<String> {
    let mut ids = HashSet::new();
    for msg in messages {
        for block in &msg.content {
            if let ContentBlock::MediaRef { media_id, .. } = block {
                ids.insert(media_id.clone());
            }
        }
    }
    ids
}

/// Loads and base64-encodes all `.media` files referenced inside `messages` for LLM dispatch.
pub async fn load_media_base64_map(
    session_dir: &Path,
    messages: &[SessionMessage],
) -> Result<HashMap<String, String>> {
    let ids = collect_referenced_media_ids(messages);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let session_dir_owned = session_dir.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<HashMap<String, String>> {
        let mut out = HashMap::with_capacity(ids.len());
        for media_id in ids {
            let path = resolve_media_path(&session_dir_owned, &media_id)?;
            if path.is_file() {
                let bytes = fs::read(&path).map_err(|e| OperonError::io(&path, e))?;
                out.insert(media_id, STANDARD.encode(bytes));
            }
        }
        Ok(out)
    })
    .await
    .map_err(|e| OperonError::Session(format!("media read task failed: {e}")))?
}

/// Copies all `.media` files referenced by `messages` from `src_dir` to `dst_dir` during `fork`.
pub fn copy_referenced_media_sync(
    src_dir: &Path,
    dst_dir: &Path,
    messages: &[SessionMessage],
) -> Result<()> {
    let ids = collect_referenced_media_ids(messages);
    for media_id in ids {
        let src = resolve_media_path(src_dir, &media_id)?;
        if src.is_file() {
            fs::create_dir_all(dst_dir).map_err(|e| OperonError::io(dst_dir, e))?;
            let dst = resolve_media_path(dst_dir, &media_id)?;
            fs::copy(&src, &dst).map_err(|e| OperonError::io(&dst, e))?;
        }
    }
    Ok(())
}

/// Deletes any `med_*.media` file in `session_dir` no longer referenced by `surviving_messages`.
pub fn prune_unreferenced_media_sync(
    session_dir: &Path,
    surviving_messages: &[SessionMessage],
) -> Result<()> {
    if !session_dir.is_dir() {
        return Ok(());
    }
    let keep = collect_referenced_media_ids(surviving_messages);
    let entries = fs::read_dir(session_dir).map_err(|e| OperonError::io(session_dir, e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && let Some(media_id) = name.strip_suffix(".media")
            && media_id.starts_with("med_")
            && !keep.contains(media_id)
        {
            let _ = fs::remove_file(&path);
        }
    }
    Ok(())
}
