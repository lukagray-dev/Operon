//! Unit tests for `view_media`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use uuid::Uuid;

use crate::config::atomic::PathLockRegistry;
use crate::config::{OperonPaths, bootstrap_operon_dir};
use crate::context::types::ContentBlock;
use crate::providers::{ModelConfig, Provider};

use super::args::parse_args;
use super::executor::execute;

struct TempWs(
    PathBuf,
    OperonPaths,
    PathBuf,
    PathBuf,
    Arc<PathLockRegistry>,
);
impl TempWs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-vm-{label}-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(root.join("dot-operon"));
        bootstrap_operon_dir(&paths).unwrap();
        let ws = paths.workspace_dir();
        let sess_dir = paths.work_sessions_dir().join("wrk_test");
        fs::create_dir_all(&sess_dir).unwrap();
        Self(root, paths, ws, sess_dir, Arc::new(PathLockRegistry::new()))
    }
}
impl Drop for TempWs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn loads_supported_images_blocks_non_vision_and_redirects_text_files() {
    let env = TempWs::new("media");
    fs::write(env.2.join("ui.png"), [0x89, b'P', b'N', b'G']).unwrap();
    fs::write(env.2.join("notes.rs"), "fn main() {}\n").unwrap();

    let args_img = parse_args(&json!({ "paths": ["ui.png"] })).unwrap();

    // Non-vision model fails fast.
    let no_vision = ModelConfig {
        provider: Provider::OpenAi,
        model_id: "text-only".into(),
        context_window: 128_000,
        max_output_tokens: 4096,
        supports_vision: false,
        supports_video: false,
        supports_reasoning: false,
    };
    let denied = execute(
        &env.1,
        &env.4,
        &env.3,
        Some(&env.2.to_string_lossy()),
        &no_vision,
        &args_img,
    )
    .await;
    assert!(denied.is_error);
    assert!(
        denied
            .content
            .contains("=== ERROR: Unsupported Capability (view_media) ===")
    );

    // Vision model loads image into .media and emits MediaRef.
    let vision = ModelConfig {
        supports_vision: true,
        ..no_vision.clone()
    };
    let ok = execute(
        &env.1,
        &env.4,
        &env.3,
        Some(&env.2.to_string_lossy()),
        &vision,
        &args_img,
    )
    .await;
    assert!(!ok.is_error);
    assert!(ok.content.contains("=== Loaded 1 media file(s) ==="));
    assert_eq!(ok.media_refs.len(), 1);
    assert!(matches!(ok.media_refs[0], ContentBlock::MediaRef { .. }));

    // Text file redirects to `read_files`.
    let args_txt = parse_args(&json!({ "paths": ["notes.rs"] })).unwrap();
    let txt_res = execute(
        &env.1,
        &env.4,
        &env.3,
        Some(&env.2.to_string_lossy()),
        &vision,
        &args_txt,
    )
    .await;
    assert!(txt_res.is_error);
    assert!(
        txt_res
            .content
            .contains("=== ERROR: Invalid Media Type (view_media) ===")
    );
    assert!(txt_res.content.contains("read_files"));
}
