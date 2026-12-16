//! Session-bound file viewer. This namespace is deliberately separate from
//! workspace.* and session.*, which the mobile relay accepts automatically.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use operon_rs::{
    config::schema::{SessionMode, compute_content_hash},
    context::types::{ContentBlock, SessionBundle},
    error::{OperonError, Result as CoreResult},
    policy::path_guard::{PathBoundaryStatus, check_fs_path_boundary},
    session::store::{activity, media},
    workspace_browser as browser,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

use crate::BridgeState;
use crate::protocol::{ERR_INTERNAL, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};

#[derive(Deserialize)]
struct Request {
    session_id: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    offset: usize,
    media_id: Option<String>,
    call_id: Option<String>,
    revision: Option<String>,
    text: Option<String>,
    branch: Option<String>,
    message: Option<String>,
    #[serde(default)]
    include_unstaged: bool,
}

pub async fn handle(state: &BridgeState, method: &str, params: Value) -> Result<Value, RpcError> {
    if !matches!(
        method,
        "viewer.list_directory"
            | "viewer.read_file"
            | "viewer.save_file"
            | "viewer.git_changes"
            | "viewer.git_diff"
            | "viewer.git_commit"
            | "viewer.agent_changes"
            | "viewer.agent_diff"
            | "viewer.media"
    ) {
        return Err(RpcError::new(ERR_METHOD_NOT_FOUND, "Unknown viewer method"));
    }
    let req: Request = serde_json::from_value(params)
        .map_err(|e| RpcError::new(ERR_INVALID_PARAMS, e.to_string()))?;
    if !req.session_id.starts_with("wrk_") && !req.session_id.starts_with("res_")
        || !req
            .session_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Expected a Work or Research session",
        ));
    }
    let bundle = state
        .session_store
        .load_bundle(&req.session_id)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    if bundle.id != req.session_id
        || bundle.connector_id.is_some()
        || (method != "viewer.media" && bundle.mode != SessionMode::Work)
    {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "This session does not support the requested viewer",
        ));
    }
    let session_dir = state.session_store.session_dir_for_bundle(&bundle);
    let locks = state.config.locks().clone();
    let paths = state.config.paths().clone();
    let allowed = if method == "viewer.read_file" && req.call_id.is_some() {
        state
            .config
            .load_permissions()
            .await
            .map_err(|e| RpcError::from_operon(&e))?
            .allowed_directories
    } else {
        Vec::new()
    };
    let method = method.to_owned();
    // Avoid blocking the session event pump while Git runs or large directories sort.
    tokio::task::spawn_blocking(move || -> CoreResult<Value> {
        match method.as_str() {
            "viewer.media" => {
                return image(
                    &session_dir,
                    &bundle,
                    req.media_id.as_deref().unwrap_or_default(),
                );
            }
            "viewer.agent_changes" => {
                let files = activity::agent_files(&session_dir, &bundle.messages);
                return Ok(json!({"files": files}));
            }
            "viewer.agent_diff" => return agent_diff(&session_dir, &bundle, &req.path),
            _ => {}
        }
        let root = bundle
            .workspace_dir
            .as_deref()
            .map(|ws| paths.expand_tilde(ws))
            .transpose()?;
        if method == "viewer.read_file" {
            // An activity link can refer to a previously approved external file.
            // Recheck today's allowlist as well as the original successful result.
            let requested = Path::new(&req.path);
            let location = if requested.is_absolute() {
                requested.to_owned()
            } else {
                root.as_ref().ok_or_else(no_workspace)?.join(requested)
            };
            let target = browser::canonical(&location)?;
            browser::validate_target(&target)?;
            let workspace = root.as_deref().map(browser::canonical).transpose()?;
            let relative = workspace
                .as_ref()
                .and_then(|ws| target.strip_prefix(ws).ok());
            if relative.is_none()
                && !(recorded(&bundle, req.call_id.as_deref(), &target)
                    && check_fs_path_boundary(&paths, &target, &allowed, false)?
                        == PathBoundaryStatus::Allowed)
            {
                return Err(OperonError::PermissionDenied(
                    "File is outside the active workspace or no longer approved".into(),
                ));
            }
            let path = relative
                .unwrap_or(&target)
                .to_string_lossy()
                .replace('\\', "/");
            let text = browser::read_text(&target)?;
            return Ok(json!({
                "path": path,
                "absolute_path": target,
                "text": text,
                // A recorded read can open approved external files. Only a
                // workspace file gets the revision needed for a sidebar save.
                "revision": relative.is_some().then(|| compute_content_hash(text.as_bytes()))
            }));
        }
        let root = browser::canonical(&root.ok_or_else(no_workspace)?)?;
        browser::validate_target(&root)?;
        match method.as_str() {
            "viewer.list_directory" => browser::list_directory(&root, &req.path, req.offset),
            "viewer.save_file" => browser::save_text(
                &locks,
                &root,
                &req.path,
                req.revision
                    .as_deref()
                    .ok_or_else(|| missing_field("revision"))?,
                req.text.ok_or_else(|| missing_field("text"))?,
            ),
            "viewer.git_changes" => browser::git_changes(&root),
            "viewer.git_diff" => browser::git_diff(&root, &req.path),
            "viewer.git_commit" => browser::git_commit(
                &locks,
                &root,
                req.branch
                    .as_deref()
                    .ok_or_else(|| missing_field("branch"))?,
                req.message
                    .as_deref()
                    .ok_or_else(|| missing_field("message"))?,
                req.include_unstaged,
            ),
            _ => Err(OperonError::Validation("Unknown viewer operation".into())),
        }
    })
    .await
    .map_err(|e| RpcError::new(ERR_INTERNAL, e.to_string()))?
    .map_err(|e| RpcError::from_operon(&e))
}

fn missing_field(name: &str) -> OperonError {
    OperonError::Validation(format!("Expected {name}"))
}

fn no_workspace() -> OperonError {
    OperonError::Validation("Choose a project workspace to browse files".into())
}

fn recorded(bundle: &SessionBundle, call_id: Option<&str>, target: &Path) -> bool {
    bundle
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .any(|block| {
            let ContentBlock::ToolResult {
                tool_use_id,
                file_outcomes,
                ..
            } = block
            else {
                return false;
            };
            Some(tool_use_id.as_str()) == call_id
                && file_outcomes.iter().any(|file| {
                    file.status != "failed"
                        && file.resolved_path.as_deref().map(Path::new) == Some(target)
                })
        })
}

fn agent_diff(dir: &Path, bundle: &SessionBundle, path: &str) -> CoreResult<Value> {
    // Both native Windows identities and slash-normalized sidebar paths can
    // arrive here. Reuse the recorded identity without touching the current file.
    let files = activity::agent_files(dir, &bundle.messages);
    let requested = Path::new(path);
    let candidates: Vec<_> = files
        .iter()
        .filter(|file| {
            Path::new(&file.resolved_path) == requested || Path::new(&file.path) == requested
        })
        .collect();
    let [target] = candidates.as_slice() else {
        return Ok(
            json!({"sections":[],"notice":"A verified session diff is unavailable for this path."}),
        );
    };
    let identity = &target.resolved_path;
    let mut changes = activity::agent_changes(dir, &bundle.messages, identity);
    if changes.len() != 1 {
        return Ok(
            json!({"sections":[],"notice":"A verified session diff is unavailable for this path."}),
        );
    }
    let change = changes.remove(0);
    let sections: Vec<_> = change
        .segments
        .into_iter()
        .enumerate()
        .map(|(index, segment)| {
            json!({
                "title": format!("Agent edits · {}", index + 1),
                "before": segment.before,
                "after": segment.after
            })
        })
        .collect();
    let mut result = json!({"sections": sections});
    if change.incomplete {
        result["notice"] = json!("Some recorded file versions are unavailable on this device.");
    }
    Ok(result)
}

/// Only read media referenced by this particular session. Unsupported types
/// remain metadata-only in the sidebar, and never enter a webview as markup.
fn image(dir: &Path, bundle: &SessionBundle, id: &str) -> CoreResult<Value> {
    let mime = bundle
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .find_map(|block| match block {
            ContentBlock::MediaRef {
                media_id,
                mime_type,
                ..
            } if media_id == id => Some(mime_type.as_str()),
            _ => None,
        })
        .ok_or_else(|| OperonError::NotFound("Attachment not present in this session".into()))?;
    if !matches!(
        mime,
        "image/jpeg" | "image/png" | "image/gif" | "image/webp" | "image/bmp" | "image/avif"
    ) {
        return Err(OperonError::Validation("Unsupported image preview".into()));
    }
    let path = media::resolve_media_path(dir, id)?;
    let info = path
        .symlink_metadata()
        .map_err(|e| OperonError::io(&path, e))?;
    if !info.is_file() || info.len() > media::MAX_MEDIA_ATTACHMENT_BYTES as u64 {
        return Err(OperonError::Validation("Invalid attachment or size".into()));
    }
    let bytes = std::fs::read(&path).map_err(|e| OperonError::io(&path, e))?;
    Ok(json!({"mime_type":mime,"data_base64":STANDARD.encode(bytes)}))
}
