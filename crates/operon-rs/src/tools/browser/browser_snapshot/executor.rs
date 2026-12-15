//! Core execution logic for `browser_snapshot` with vision-aware screenshot attachment.

use std::path::Path;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::config::atomic::PathLockRegistry;
use crate::context::types::ContentBlock;
use crate::providers::ModelConfig;
use crate::session::store::media::save_media_bytes;
use crate::tools::browser::{
    BrowserErrorKind, BrowserHost, BrowserHostError, BrowserSnapshotRequest,
};

use super::args::BrowserSnapshotArgs;
use super::error::format_snapshot_error;
use super::output::format_snapshot_result;

/// Execution outcome returned to `tools::dispatcher`.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserSnapshotExecution {
    /// Raw-text snapshot banner or 3-part error.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
    /// Optional persisted `MediaRef` when `include_screenshot: true` on a vision model.
    pub media_refs: Vec<ContentBlock>,
}

/// Executes `browser_snapshot` against `BrowserHost`, persisting optional screenshots
/// into `<session_dir>/med_<ULID>.media` for vision-capable models.
pub async fn execute(
    browser_host: Option<&Arc<dyn BrowserHost>>,
    locks: &Arc<PathLockRegistry>,
    session_dir: &Path,
    model_cfg: &ModelConfig,
    args: &BrowserSnapshotArgs,
) -> BrowserSnapshotExecution {
    let Some(host) = browser_host else {
        return BrowserSnapshotExecution {
            content: format_snapshot_error(&BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "No BrowserHost backend is available on this surface.",
            )),
            is_error: true,
            media_refs: Vec::new(),
        };
    };

    let want_screenshot = args.include_screenshot && model_cfg.supports_vision;
    let res = match host
        .snapshot(BrowserSnapshotRequest {
            tab_id: args.tab_id,
            max_chars: args.max_chars,
            include_screenshot: want_screenshot,
        })
        .await
    {
        Ok(ok) => ok,
        Err(err) => {
            return BrowserSnapshotExecution {
                content: format_snapshot_error(&err),
                is_error: true,
                media_refs: Vec::new(),
            };
        }
    };

    let mut media_refs = Vec::new();
    let mut screenshot_note: Option<String> = None;

    if args.include_screenshot && !model_cfg.supports_vision {
        screenshot_note = Some(format!(
            "Screenshot note: omitted viewport screenshot because active model '{}' does not support vision; text & element refs captured normally.",
            model_cfg.model_id
        ));
    } else if want_screenshot
        && let Some(raw_b64) = res
            .screenshot_base64
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        let cleaned_b64 = raw_b64
            .split_once(',')
            .map(|(_, rhs)| rhs)
            .unwrap_or(raw_b64);
        if let Ok(bytes) = STANDARD.decode(cleaned_b64) {
            let mime = res
                .screenshot_mime_type
                .as_deref()
                .filter(|m| m.starts_with("image/"))
                .unwrap_or("image/png");
            let ext = if mime == "image/jpeg" { "jpg" } else { "png" };
            let filename = format!("browser-snapshot-tab-{}.{ext}", res.tab_id);
            let byte_len = bytes.len();
            match save_media_bytes(locks, session_dir, &filename, mime, bytes).await {
                Ok(media_ref) => {
                    media_refs.push(media_ref);
                    screenshot_note = Some(format!(
                        "Screenshot: attached viewport capture ({mime}, {byte_len} bytes)."
                    ));
                }
                Err(err) => {
                    screenshot_note = Some(format!(
                        "Screenshot note: failed to persist viewport screenshot ({err}); text snapshot succeeded."
                    ));
                }
            }
        }
    }

    BrowserSnapshotExecution {
        content: format_snapshot_result(&res, args.max_chars, screenshot_note.as_deref()),
        is_error: false,
        media_refs,
    }
}
