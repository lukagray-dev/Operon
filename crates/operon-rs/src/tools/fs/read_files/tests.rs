//! Unit tests for `read_files`.

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use uuid::Uuid;

use crate::config::{OperonPaths, bootstrap_operon_dir};
use crate::tools::dispatcher::ReadLedger;

use super::args::parse_args;
use super::executor::execute;

struct TempWs(PathBuf, OperonPaths, PathBuf);
impl TempWs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("operon-rf-{label}-{}", Uuid::new_v4()));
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
fn reads_batches_with_ranges_caps_large_files_and_tracks_ledger() {
    let env = TempWs::new("batch");
    fs::write(env.2.join("a.txt"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
    let big = (1..=1200)
        .map(|i| format!("row {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(env.2.join("big.txt"), big).unwrap();
    fs::write(env.2.join("img.png"), [0x89, b'P', b'N', b'G', 0x00, 0x01]).unwrap();

    let args = parse_args(&json!({
        "paths": ["a.txt#2-4", "a.txt#4-EOF", "big.txt", "img.png"]
    }))
    .unwrap();

    let mut ledger = ReadLedger::new();
    let res = execute(&env.1, Some(&env.2.to_string_lossy()), &args, &mut ledger);

    assert!(!res.is_error);
    // Successful slices carry actual endpoints, independently of request syntax.
    assert_eq!(res.file_outcomes.len(), 4);
    let first = res.file_outcomes[0].range.as_ref().unwrap();
    assert_eq!((first.start, first.end), (2, 4));
    assert_eq!(
        first.sha256,
        crate::session::store::activity::digest("two\nthree\nfour")
    );
    assert_eq!(res.file_outcomes[1].range.as_ref().unwrap().end, 5);
    assert_eq!(res.file_outcomes[2].range.as_ref().unwrap().end, 1000);
    assert_eq!(res.file_outcomes[3].status, "failed");
    assert!(res.file_outcomes[3].range.is_none());
    assert!(
        res.content
            .contains("=== a.txt | Line 2 to 4 ===\ntwo\nthree\nfour")
    );
    assert!(
        res.content
            .contains("=== a.txt | Line 4 to End Of File ===\nfour\nfive")
    );
    assert!(res.content.contains("File is too big (1200 lines total)"));
    assert!(
        res.content
            .contains("=== img.png | ERROR: Binary file detected (image/png)")
    );
    assert!(ledger.has_read(&fs::canonicalize(env.2.join("a.txt")).unwrap()));
    assert!(!ledger.has_read(&fs::canonicalize(env.2.join("img.png")).unwrap()));
}

#[test]
fn missing_file_suggests_similar_names_and_sets_is_error_when_all_fail() {
    let env = TempWs::new("missing");
    fs::write(env.2.join("config.toml"), "[package]\n").unwrap();

    let args = parse_args(&json!({ "paths": ["conifg.toml"] })).unwrap();
    let mut ledger = ReadLedger::new();
    let res = execute(&env.1, Some(&env.2.to_string_lossy()), &args, &mut ledger);

    assert!(res.is_error);
    assert!(
        res.content
            .contains("=== ERROR: Read Failed (read_files) ===")
    );
    assert!(res.content.contains("Did you mean: config.toml?"));
}
