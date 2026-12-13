//! Executor for `view_media`: capability guard, MIME & 20 MB checks, UTF-8 text redirect,
//! and session `.media` attachment creation.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::config::atomic::PathLockRegistry;
use crate::config::paths::OperonPaths;
use crate::context::types::ContentBlock;
use crate::policy::path_guard::resolve_fs_target_path;
use crate::providers::ModelConfig;
use crate::session::store::media::{MAX_MEDIA_ATTACHMENT_BYTES, save_media_bytes};

use super::args::ViewMediaArgs;
use super::error::format_view_media_error;
use super::output::{LoadedMediaSummary, format_loaded_media};

/// Outcome of executing `view_media`.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewMediaExecution {
    /// Raw-text banner or 3-part error.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
    /// Persisted `MediaRef` blocks attached to the `MessageRole::Tool` message.
    pub media_refs: Vec<ContentBlock>,
}

/// Loads supported images/videos into `<session_dir>/med_<ULID>.media` for the active model.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    session_dir: &Path,
    workspace_dir: Option<&str>,
    model_cfg: &ModelConfig,
    args: &ViewMediaArgs,
) -> ViewMediaExecution {
    if !model_cfg.supports_vision && !model_cfg.supports_video {
        return ViewMediaExecution {
            content: format_view_media_error(
                "Unsupported Capability",
                &format!(
                    "Active model '{}' does not support image/video input.",
                    model_cfg.model_id
                ),
                "Provider model metadata reports supports_vision=false and supports_video=false.",
                "Use text-based inspection tools or ask the user to switch to a vision-capable model.",
            ),
            is_error: true,
            media_refs: Vec::new(),
        };
    }

    let mut summaries = Vec::with_capacity(args.paths.len());
    let mut media_refs = Vec::with_capacity(args.paths.len());

    for raw_path in &args.paths {
        let resolved = match resolve_fs_target_path(paths, workspace_dir, raw_path) {
            Ok(p) => p,
            Err(err) => {
                return ViewMediaExecution {
                    content: format_view_media_error(
                        "Invalid Path",
                        &err.to_string(),
                        &format!("Requested path: '{raw_path}'"),
                        r#"Provide a valid image or video path. Example: {"paths": ["screenshot.png"]}"#,
                    ),
                    is_error: true,
                    media_refs: Vec::new(),
                };
            }
        };

        if !resolved.is_file() {
            return ViewMediaExecution {
                content: format_view_media_error(
                    "Not Found",
                    &format!("Media file not found: '{raw_path}'."),
                    &format!("Resolved path checked: '{}'", resolved.display()),
                    "Verify the filename with `glob_search` or `list_dir`.",
                ),
                is_error: true,
                media_refs: Vec::new(),
            };
        }

        let mime = match detect_supported_media_mime(&resolved) {
            Some(m) => m,
            None => {
                // Check if this is actually a UTF-8 text file so we give the explicit redirect.
                let is_utf8_text = fs::read(&resolved)
                    .ok()
                    .is_some_and(|b| !b.contains(&0x00) && std::str::from_utf8(&b).is_ok());
                let (what, fix) = if is_utf8_text {
                    (
                        format!("'{raw_path}' is a UTF-8 text file, not an image or video."),
                        format!(
                            r#"Use `read_files` to inspect text files. Example: {{"paths": ["{raw_path}"]}}"#
                        ),
                    )
                } else {
                    (
                        format!("Unsupported media format for '{raw_path}'."),
                        "Supported formats: .png, .jpg, .jpeg, .webp, .gif, .mp4, .webm, .mov."
                            .to_string(),
                    )
                };
                return ViewMediaExecution {
                    content: format_view_media_error(
                        "Invalid Media Type",
                        &what,
                        &format!("Resolved path: '{}'", resolved.display()),
                        &fix,
                    ),
                    is_error: true,
                    media_refs: Vec::new(),
                };
            }
        };

        if mime.starts_with("image/") && !model_cfg.supports_vision {
            return ViewMediaExecution {
                content: format_view_media_error(
                    "Unsupported Capability",
                    &format!(
                        "Active model '{}' does not support image input.",
                        model_cfg.model_id
                    ),
                    &format!("Attempted to view image '{raw_path}' ({mime})."),
                    "Switch to a vision-capable model or use text-based inspection tools.",
                ),
                is_error: true,
                media_refs: Vec::new(),
            };
        }

        if mime.starts_with("video/") && !model_cfg.supports_video {
            return ViewMediaExecution {
                content: format_view_media_error(
                    "Unsupported Capability",
                    &format!(
                        "Active model '{}' does not support video input.",
                        model_cfg.model_id
                    ),
                    &format!("Attempted to view video '{raw_path}' ({mime})."),
                    "Switch to a video-capable model (such as Gemini) or inspect image frames.",
                ),
                is_error: true,
                media_refs: Vec::new(),
            };
        }

        let bytes = match fs::read(&resolved) {
            Ok(b) => b,
            Err(err) => {
                return ViewMediaExecution {
                    content: format_view_media_error(
                        "Read Failed",
                        &format!("Failed to read media file '{raw_path}': {err}"),
                        &format!("Resolved path: '{}'", resolved.display()),
                        "Check file permissions and retry.",
                    ),
                    is_error: true,
                    media_refs: Vec::new(),
                };
            }
        };

        if bytes.len() > MAX_MEDIA_ATTACHMENT_BYTES {
            return ViewMediaExecution {
                content: format_view_media_error(
                    "File Too Large",
                    &format!(
                        "Media file '{raw_path}' exceeds the 20 MB per-file limit ({} bytes).",
                        bytes.len()
                    ),
                    &format!("Resolved path: '{}'", resolved.display()),
                    "Resize or compress the media file below 20 MB and retry.",
                ),
                is_error: true,
                media_refs: Vec::new(),
            };
        }

        let filename = resolved
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("media")
            .to_string();
        let size_bytes = bytes.len() as u64;

        let media_ref = match save_media_bytes(locks, session_dir, &filename, mime, bytes).await {
            Ok(block) => block,
            Err(err) => {
                return ViewMediaExecution {
                    content: format_view_media_error(
                        "Attachment Save Failed",
                        &err.to_string(),
                        &format!("Session directory: '{}'", session_dir.display()),
                        "Verify session storage permissions and retry.",
                    ),
                    is_error: true,
                    media_refs: Vec::new(),
                };
            }
        };

        summaries.push(LoadedMediaSummary {
            path: raw_path.clone(),
            mime_type: mime.to_string(),
            size_bytes,
        });
        media_refs.push(media_ref);
    }

    ViewMediaExecution {
        content: format_loaded_media(&summaries),
        is_error: false,
        media_refs,
    }
}

fn detect_supported_media_mime(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "mp4" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        _ => None,
    }
}
