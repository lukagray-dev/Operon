//! Unit tests for `list_dir`.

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
        let root = std::env::temp_dir().join(format!("operon-ld-{label}-{}", Uuid::new_v4()));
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
fn lists_dirs_first_with_sizes_depth_gitignore_only_and_empty_dir_banner() {
    let env = TempWs::new("depth");
    fs::create_dir_all(env.2.join("empty_sub")).unwrap();
    fs::create_dir_all(env.2.join("src")).unwrap();
    fs::create_dir_all(env.2.join("target")).unwrap();
    fs::create_dir_all(env.2.join("ignored_dir")).unwrap();
    fs::write(env.2.join(".gitignore"), "ignored_dir/\n").unwrap();
    fs::write(env.2.join("src/lib.rs"), "pub fn hi() {}\n").unwrap();
    fs::write(env.2.join("target/out.bin"), "abcd").unwrap();
    fs::write(env.2.join("ignored_dir/secret.txt"), "nope").unwrap();
    fs::write(env.2.join("app.ts"), "hi").unwrap();

    let args_d2 = parse_args(&json!({ "depth": 2 })).unwrap();
    let res = execute(&env.1, Some(&env.2.to_string_lossy()), &args_d2);
    assert!(!res.is_error);
    assert!(res.content.contains("[DIR] empty_sub/ # 0B"));
    assert!(res.content.contains("[DIR] src/ # 15B"));
    assert!(res.content.contains("[FILE] src/lib.rs # 15B"));
    assert!(res.content.contains("[DIR] target/ # 4B"));
    assert!(res.content.contains("[FILE] target/out.bin # 4B"));
    assert!(!res.content.contains("ignored_dir"));
    assert!(!res.content.contains("secret.txt"));
    assert!(res.content.contains("[FILE] app.ts # 2B"));

    let empty_args = parse_args(&json!({ "path": "empty_sub" })).unwrap();
    let empty_res = execute(&env.1, Some(&env.2.to_string_lossy()), &empty_args);
    assert!(!empty_res.is_error);
    assert!(empty_res.content.contains("(0 items; directory is empty)"));
}
