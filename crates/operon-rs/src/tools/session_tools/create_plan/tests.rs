//! Unit tests for `create_plan`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use uuid::Uuid;

use crate::config::atomic::PathLockRegistry;
use crate::config::{OperonPaths, bootstrap_operon_dir};

use super::args::parse_args;
use super::executor::{execute, sanitize_plan_filename};

struct TempWs(PathBuf, OperonPaths, Arc<PathLockRegistry>);
impl TempWs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-cp-{label}-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(root.join("dot-operon"));
        bootstrap_operon_dir(&paths).unwrap();
        Self(root, paths, Arc::new(PathLockRegistry::new()))
    }
}
impl Drop for TempWs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn sanitizes_titles_and_writes_inside_dot_operon() {
    assert_eq!(sanitize_plan_filename(None), "PLAN.md");
    assert_eq!(
        sanitize_plan_filename(Some("Phase 5 Security Gate!")),
        "phase-5-security-gate.md"
    );
    assert_eq!(sanitize_plan_filename(Some("../evil")), "PLAN.md");

    let env = TempWs::new("plan");
    let proj = env.0.join("my-repo");
    fs::create_dir_all(&proj).unwrap();

    let args = parse_args(&json!({
        "title": "Auth Refactor",
        "content": "# Plan\n- Step 1"
    }))
    .unwrap();
    let res = execute(&env.1, &env.2, Some(&proj.to_string_lossy()), &args).await;
    assert!(!res.is_error);
    assert!(res.content.contains("=== Plan Created ==="));
    let expected = proj.join(".operon").join("auth-refactor.md");
    assert!(expected.is_file());
    assert!(fs::read_to_string(&expected).unwrap().contains("- Step 1"));
}
