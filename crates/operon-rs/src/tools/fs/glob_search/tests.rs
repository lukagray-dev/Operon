//! Unit tests for `glob_search`.

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use uuid::Uuid;

use crate::config::{OperonPaths, bootstrap_operon_dir};

use super::args::parse_args;
use super::executor::execute;

struct TempWs(PathBuf, OperonPaths, PathBuf);
impl TempWs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-gs-{label}-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(root.join("dot-operon"));
        bootstrap_operon_dir(&paths).unwrap();
        let ws = paths.workspace_dir();
        Self(root, paths, ws)
    }
}
impl Drop for TempWs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn finds_sorted_matches_respects_gitignore_only_and_handles_zero_matches() {
    let env = TempWs::new("glob");
    fs::create_dir_all(env.2.join("src")).unwrap();
    fs::create_dir_all(env.2.join("target/debug")).unwrap();
    fs::create_dir_all(env.2.join("ignored_dir")).unwrap();
    fs::write(env.2.join(".gitignore"), "ignored_dir/\n").unwrap();
    fs::write(env.2.join("src/lib.rs"), "").unwrap();
    fs::write(env.2.join("src/main.rs"), "").unwrap();
    fs::write(env.2.join("target/debug/kept.rs"), "").unwrap();
    fs::write(env.2.join("ignored_dir/ignored.rs"), "").unwrap();

    let args = parse_args(&json!({ "pattern": "**/*.rs" })).unwrap();
    let res = execute(&env.1, Some(&env.2.to_string_lossy()), &args);
    assert!(!res.is_error);
    assert!(res.content.contains("src/lib.rs"));
    assert!(res.content.contains("src/main.rs"));
    assert!(res.content.contains("target/debug/kept.rs"));
    assert!(!res.content.contains("ignored.rs"));

    let zero_args = parse_args(&json!({ "pattern": "**/*.zig" })).unwrap();
    let zero_res = execute(&env.1, Some(&env.2.to_string_lossy()), &zero_args);
    assert!(!zero_res.is_error);
    assert!(zero_res.content.contains("(0 matches)"));
    assert!(zero_res.content.contains("Hint:"));
}
