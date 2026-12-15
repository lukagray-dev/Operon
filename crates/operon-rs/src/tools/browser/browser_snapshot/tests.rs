//! Unit tests for `browser_snapshot`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;
use uuid::Uuid;

use crate::config::atomic::PathLockRegistry;
use crate::context::types::ContentBlock;
use crate::providers::{ModelConfig, Provider};
use crate::tools::browser::{
    BrowserClickRequest, BrowserClickResult, BrowserErrorKind, BrowserFillField, BrowserFillResult,
    BrowserFuture, BrowserHost, BrowserHostError, BrowserNavigateAction, BrowserNavigateResult,
    BrowserScrollRequest, BrowserScrollResult, BrowserSnapshotElement, BrowserSnapshotRequest,
    BrowserSnapshotResult, BrowserTabInfo, BrowserTabsAction, BrowserTabsResult,
};

use super::args::parse_args;
use super::executor::execute;

struct StubSnapshotHost {
    with_png: bool,
}

impl BrowserHost for StubSnapshotHost {
    fn tabs(
        &self,
        _: BrowserTabsAction,
    ) -> BrowserFuture<'_, Result<BrowserTabsResult, BrowserHostError>> {
        Box::pin(async {
            Err(BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "unused",
            ))
        })
    }
    fn navigate(
        &self,
        _: Option<i64>,
        _: BrowserNavigateAction,
    ) -> BrowserFuture<'_, Result<BrowserNavigateResult, BrowserHostError>> {
        Box::pin(async {
            Err(BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "unused",
            ))
        })
    }
    fn snapshot(
        &self,
        req: BrowserSnapshotRequest,
    ) -> BrowserFuture<'_, Result<BrowserSnapshotResult, BrowserHostError>> {
        let with_png = self.with_png && req.include_screenshot;
        Box::pin(async move {
            Ok(BrowserSnapshotResult {
                tab_id: 104,
                title: "Apply — Senior Rust Engineer".into(),
                url: "https://jobs.example.com/apply/42".into(),
                elements: vec![BrowserSnapshotElement {
                    r#ref: "e1".into(),
                    role: "textbox".into(),
                    name: "Full Name".into(),
                    value: Some("".into()),
                    checked: None,
                    required: true,
                    disabled: false,
                    options: vec![],
                }],
                page_text: "Senior Rust Engineer — Full-time".into(),
                truncated: false,
                screenshot_base64: with_png.then(|| STANDARD.encode(b"\x89PNG\r\n\x1a\nfake")),
                screenshot_mime_type: with_png.then(|| "image/png".to_string()),
            })
        })
    }
    fn click(
        &self,
        _: BrowserClickRequest,
    ) -> BrowserFuture<'_, Result<BrowserClickResult, BrowserHostError>> {
        Box::pin(async {
            Err(BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "unused",
            ))
        })
    }
    fn fill(
        &self,
        _: Option<i64>,
        _: Vec<BrowserFillField>,
    ) -> BrowserFuture<'_, Result<BrowserFillResult, BrowserHostError>> {
        Box::pin(async {
            Err(BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "unused",
            ))
        })
    }
    fn scroll(
        &self,
        _: BrowserScrollRequest,
    ) -> BrowserFuture<'_, Result<BrowserScrollResult, BrowserHostError>> {
        Box::pin(async {
            Err(BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "unused",
            ))
        })
    }
    fn active_tab_summary(
        &self,
    ) -> Pin<Box<dyn Future<Output = Option<BrowserTabInfo>> + Send + '_>> {
        Box::pin(async { None })
    }
}

#[tokio::test]
async fn snapshots_attach_media_for_vision_models_and_skip_gracefully_for_non_vision() {
    let dir = std::env::temp_dir().join(format!("operon-bsnap-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let locks = Arc::new(PathLockRegistry::new());
    let host: Arc<dyn BrowserHost> = Arc::new(StubSnapshotHost { with_png: true });

    let args = parse_args(&json!({ "include_screenshot": true })).expect("valid args");

    let vision_cfg = ModelConfig {
        provider: Provider::OpenAi,
        model_id: "gpt-4o".into(),
        context_window: 128_000,
        max_output_tokens: 4096,
        supports_vision: true,
        supports_video: false,
        supports_reasoning: false,
    };
    let res_vision = execute(Some(&host), &locks, &dir, &vision_cfg, &args).await;
    assert!(!res_vision.is_error);
    assert_eq!(res_vision.media_refs.len(), 1);
    assert!(
        matches!(&res_vision.media_refs[0], ContentBlock::MediaRef { mime_type, .. } if mime_type == "image/png")
    );
    assert!(
        res_vision
            .content
            .contains("[e1] textbox \"Full Name\" (required, value=\"\")")
    );

    let text_cfg = ModelConfig {
        supports_vision: false,
        ..vision_cfg
    };
    let res_text = execute(Some(&host), &locks, &dir, &text_cfg, &args).await;
    assert!(!res_text.is_error);
    assert!(res_text.media_refs.is_empty());
    assert!(res_text.content.contains("does not support vision"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rejects_out_of_bounds_max_chars() {
    assert!(parse_args(&json!({ "max_chars": 500 })).is_err());
    assert!(parse_args(&json!({ "max_chars": 90_000 })).is_err());
}
