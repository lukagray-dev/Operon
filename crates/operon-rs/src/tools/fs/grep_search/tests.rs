//! Unit tests for `grep_search`.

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
        let root = std::env::temp_dir().join(format!("operon-gr-{label}-{}", Uuid::new_v4()));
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
fn greps_with_context_include_filter_gitignore_only_and_relative_paths() {
    let env = TempWs::new("grep");
    fs::create_dir_all(env.2.join("target/debug")).unwrap();
    fs::write(env.2.join(".gitignore"), "ignored.rs\n").unwrap();
    fs::write(env.2.join("ignored.rs"), "println!(\"skip\");\n").unwrap();
    fs::write(
        env.2.join("target/debug/kept.rs"),
        "println!(\"visible\");\n",
    )
    .unwrap();
    fs::write(
        env.2.join("main.rs"),
        "fn setup() {}\nfn main() {\n    println!(\"Hello\");\n}\n",
    )
    .unwrap();
    fs::write(env.2.join("notes.txt"), "println!(\"ignore me\");\n").unwrap();

    let args = parse_args(&json!({
        "pattern": "println!",
        "include": "*.rs",
        "context_lines": 1
    }))
    .unwrap();
    let res = execute(&env.1, Some(&env.2.to_string_lossy()), &args);
    assert!(!res.is_error);
    assert!(res.content.contains("=== main.rs (1 match) ==="));
    assert!(
        res.content
            .contains("=== target/debug/kept.rs (1 match) ===")
    );
    assert!(!res.content.contains("ignored.rs"));
    assert!(res.content.contains("L2: fn main() {"));
    assert!(res.content.contains("L3:     println!(\"Hello\");"));
    assert!(!res.content.contains("notes.txt"));

    let bad_args = parse_args(&json!({ "pattern": "(unclosed" })).unwrap();
    let bad_res = execute(&env.1, Some(&env.2.to_string_lossy()), &bad_args);
    assert!(bad_res.is_error);
    assert!(
        bad_res
            .content
            .contains("=== ERROR: Invalid Regex (grep_search) ===")
    );
}
