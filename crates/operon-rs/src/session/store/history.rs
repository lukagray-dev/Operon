//! State-consistent session rollback, self-contained `fork` bundle cloning,
//! and mutually exclusive assistant `like` / `dislike` feedback.
//!
//! What this file does:
//! - Rollback: truncates `messages` (and any paired `turn_timestamp`), reconciles
//!   `active_from_message_index` & `last_input_tokens`, prunes orphaned `.media` /
//!   `sub_<ULID>.json` / Research `sources`, and removes unreferenced `PLAN.md`/`SUMMARY.md`.
//! - Fork: creates a sibling bundle (`<prefix>_<NEW_ULID>`) with `forked_from` metadata
//!   and copied sidecars so it remains 100% self-contained for Drive sync.
//! - Feedback: updates `feedback` and `feedback_updated_at` atomically.

use chrono::Utc;
use ulid::Ulid;

use crate::config::schema::{SessionMode, SessionSummary, compute_content_hash};
use crate::context::types::{
    ContentBlock, ForkedFromMetadata, MessageFeedbackValue, MessageKind, MessageRole, SessionBundle,
};
use crate::error::{OperonError, Result};

use super::SessionStore;
use super::media::{copy_referenced_media_sync, prune_unreferenced_media_sync};
use super::research::prune_sources_for_messages;
use super::subagent::{copy_referenced_subagents_sync, prune_unreferenced_subagents_sync};
use super::work::prune_unreferenced_session_docs_sync;

/// Feedback update return value matching `SessionFeedbackResult` in TypeScript.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FeedbackUpdateResult {
    /// Always `true` when persisted.
    pub ok: bool,
    /// Updated feedback value (`"like"`, `"dislike"`, or `null`).
    pub feedback: Option<MessageFeedbackValue>,
    /// ISO-8601 UTC timestamp of update (`null` when cleared).
    pub feedback_updated_at: Option<String>,
}

/// Rolls back `session_id` to `message_id` (inclusive of `message_id` when `inclusive == true`,
/// or strictly before `message_id` when `inclusive == false`, e.g., editing a user prompt).
pub async fn rollback_session(
    store: &SessionStore,
    session_id: &str,
    message_id: &str,
    inclusive: bool,
) -> Result<SessionBundle> {
    let mut bundle = store.load_bundle(session_id).await?;
    let session_dir = store.session_dir_for_bundle(&bundle);

    truncate_bundle(&mut bundle, message_id, inclusive)?;
    bundle.updated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    store.save_bundle_and_sync_index(&bundle).await?;
    prune_rollback_sidecars(&session_dir, &bundle).await?;
    Ok(bundle)
}

/// Validate that each retained attachment belongs to the user prompt being edited.
pub(crate) fn retained_prompt_media(
    bundle: &SessionBundle,
    message_id: &str,
    retained_ids: &[String],
) -> Result<Vec<ContentBlock>> {
    let prompt = bundle
        .messages
        .iter()
        .find(|message| {
            message.id == message_id
                && message.role == MessageRole::User
                && message.kind == MessageKind::Message
        })
        .ok_or_else(|| OperonError::NotFound("Prompt to edit no longer exists".into()))?;
    let ids: std::collections::HashSet<_> = retained_ids.iter().collect();
    let refs: Vec<_> = prompt.content.iter().filter(|block| {
        matches!(block, ContentBlock::MediaRef { media_id, .. } if ids.contains(media_id))
    }).cloned().collect();
    if refs.len() != ids.len() {
        return Err(OperonError::Validation(
            "A retained attachment is no longer on this prompt".into(),
        ));
    }
    Ok(refs)
}

/// Update history bookkeeping before the caller commits the replacement turn.
pub(crate) fn truncate_bundle(
    bundle: &mut SessionBundle,
    message_id: &str,
    inclusive: bool,
) -> Result<()> {
    let session_id = &bundle.id;
    let target_idx = bundle
        .messages
        .iter()
        .position(|m| m.id == message_id)
        .ok_or_else(|| {
            OperonError::NotFound(format!(
                "message_id '{message_id}' not found in session '{session_id}'"
            ))
        })?;

    let mut cutoff = if inclusive {
        target_idx + 1
    } else {
        target_idx
    };
    // Never leave an orphaned `turn_timestamp` marker at the tail of `messages`.
    while cutoff > 0 && bundle.messages[cutoff - 1].kind == MessageKind::TurnTimestamp {
        cutoff -= 1;
    }

    bundle.messages.truncate(cutoff);

    // Reconcile `active_from_message_index` if one or more compaction checkpoints were removed.
    if bundle.context.active_from_message_index >= bundle.messages.len() {
        bundle.context.active_from_message_index = bundle
            .messages
            .iter()
            .rposition(|m| m.kind == MessageKind::Compaction)
            .unwrap_or(0);
    }

    // Reconcile `last_input_tokens` from the last surviving assistant usage.
    bundle.context.last_input_tokens = bundle
        .messages
        .iter()
        .rev()
        .find(|m| m.role == MessageRole::Assistant && m.usage.is_some())
        .and_then(|m| m.usage.map(|u| u.input_tokens))
        .unwrap_or(0);

    // Prune Research sources only assigned by truncated search results.
    if bundle.mode == SessionMode::Research
        && let Some(sources) = &mut bundle.sources
    {
        prune_sources_for_messages(sources, &bundle.messages);
    }

    Ok(())
}

/// Clean up sidecars after the new transcript is saved. Retained media remains live.
pub(crate) async fn prune_rollback_sidecars(
    session_dir: &std::path::Path,
    bundle: &SessionBundle,
) -> Result<()> {
    // Clean up orphaned `.media`, `sub_*.json`, and unreferenced `PLAN.md` / `SUMMARY.md`.
    let dir_clone = session_dir.to_path_buf();
    let surviving_clone = bundle.messages.clone();
    let is_work = bundle.mode == SessionMode::Work;
    tokio::task::spawn_blocking(move || -> Result<()> {
        super::activity::prune_snapshots(&dir_clone, &surviving_clone)?;
        prune_unreferenced_media_sync(&dir_clone, &surviving_clone)?;
        prune_unreferenced_subagents_sync(&dir_clone, &surviving_clone)?;
        if is_work {
            prune_unreferenced_session_docs_sync(&dir_clone, &surviving_clone);
        }
        Ok(())
    })
    .await
    .map_err(|e| OperonError::Session(format!("rollback cleanup task failed: {e}")))?
}

/// Forks `session_id` into an independent sibling session bundle up to `message_id`
/// (or the full transcript when `message_id` is `None`).
pub async fn fork_session(
    store: &SessionStore,
    session_id: &str,
    message_id: Option<&str>,
) -> Result<SessionSummary> {
    let source = store.load_bundle(session_id).await?;
    let src_dir = store.session_dir_for_bundle(&source);

    let cut_idx = match message_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(target_id) => Some(
            source
                .messages
                .iter()
                .position(|m| m.id == target_id)
                .ok_or_else(|| {
                    OperonError::NotFound(format!(
                        "fork target message_id '{target_id}' not found in '{session_id}'"
                    ))
                })?,
        ),
        None => None,
    };

    let cloned_messages = match cut_idx {
        Some(idx) => source.messages[..=idx].to_vec(),
        None => source.messages.clone(),
    };

    let prefix = if source.connector_id.is_some() {
        "chn"
    } else if source.mode == SessionMode::Research {
        "res"
    } else {
        "wrk"
    };
    let new_id = format!("{prefix}_{}", Ulid::new());
    let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

    let mut forked_context = source.context.clone();
    if forked_context.active_from_message_index >= cloned_messages.len() {
        forked_context.active_from_message_index = cloned_messages
            .iter()
            .rposition(|m| m.kind == MessageKind::Compaction)
            .unwrap_or(0);
    }

    let forked_sources = source.sources.clone().map(|mut srcs| {
        prune_sources_for_messages(&mut srcs, &cloned_messages);
        srcs
    });

    let lineage_msg_id = message_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| cloned_messages.last().map(|m| m.id.clone()));

    let forked_bundle = SessionBundle {
        version: source.version,
        id: new_id.clone(),
        title: format!("{} (Fork)", source.title),
        mode: source.mode,
        host: source.host,
        connector_id: source.connector_id.clone(),
        connector_peer_id: source.connector_peer_id.clone(),
        mcp_server_ids: Default::default(),
        parent_session_id: None,
        forked_from: lineage_msg_id.map(|msg_id| ForkedFromMetadata {
            session_id: source.id.clone(),
            message_id: msg_id,
            forked_at: now.clone(),
        }),
        workspace_dir: source.workspace_dir.clone(),
        provider: source.provider.clone(),
        model: source.model.clone(),
        created_at: now.clone(),
        updated_at: now.clone(),
        todos: source.todos.clone(),
        context: forked_context,
        initial_snapshot: source.initial_snapshot.clone(),
        sources: forked_sources,
        messages: cloned_messages.clone(),
    };

    let dst_dir = store.session_dir_for_bundle(&forked_bundle);
    let msgs_for_copy = cloned_messages;
    tokio::task::spawn_blocking(move || -> Result<()> {
        super::activity::copy_snapshots(&src_dir, &dst_dir, &msgs_for_copy)?;
        copy_referenced_media_sync(&src_dir, &dst_dir, &msgs_for_copy)?;
        copy_referenced_subagents_sync(&src_dir, &dst_dir, &msgs_for_copy)?;
        Ok(())
    })
    .await
    .map_err(|e| OperonError::Session(format!("fork sidecar copy failed: {e}")))??;

    let bytes = store.write_bundle_only(&forked_bundle).await?;
    let summary = SessionSummary {
        id: forked_bundle.id.clone(),
        mode: forked_bundle.mode,
        connector_id: forked_bundle.connector_id.clone(),
        title: forked_bundle.title.clone(),
        host: forked_bundle.host,
        workspace_dir: forked_bundle.workspace_dir.clone(),
        created_at: forked_bundle.created_at.clone(),
        updated_at: forked_bundle.updated_at.clone(),
        message_count: SessionStore::count_visible_messages(&forked_bundle.messages),
        pinned: false,
        content_hash: compute_content_hash(&bytes),
    };
    store.insert_summary_in_index(summary.clone()).await?;
    Ok(summary)
}

/// Updates mutually exclusive `like` / `dislike` / `null` feedback on an assistant message.
pub async fn set_message_feedback(
    store: &SessionStore,
    session_id: &str,
    message_id: &str,
    feedback: Option<MessageFeedbackValue>,
) -> Result<FeedbackUpdateResult> {
    let mut bundle = store.load_bundle(session_id).await?;
    let target = bundle
        .messages
        .iter_mut()
        .find(|m| m.id == message_id && m.role == MessageRole::Assistant)
        .ok_or_else(|| {
            OperonError::NotFound(format!(
                "assistant message '{message_id}' not found in session '{session_id}'"
            ))
        })?;

    let updated_at =
        feedback.map(|_| Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    target.feedback = feedback;
    target.feedback_updated_at = updated_at.clone();

    store.write_bundle_only(&bundle).await?;
    Ok(FeedbackUpdateResult {
        ok: true,
        feedback,
        feedback_updated_at: updated_at,
    })
}
