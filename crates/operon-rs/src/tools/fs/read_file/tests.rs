//! Unit tests for `read_file`.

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
fn reads_single_file_with_typed_ranges_line_numbers_and_cap() {
    let env = TempWs::new("single");
    fs::write(env.2.join("a.txt"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
    let big = (1..=1200)
        .map(|i| format!("row {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(env.2.join("big.txt"), big).unwrap();
    fs::write(env.2.join("img.png"), [0x89, b'P', b'N', b'G', 0x00, 0x01]).unwrap();

    let mut ledger = ReadLedger::new();

    // Targeted range with numbered lines
    let args = parse_args(&json!({ "path": "a.txt", "start_line": 2, "end_line": 4 })).unwrap();
    let res = execute(&env.1, Some(&env.2.to_string_lossy()), &args, &mut ledger);
    assert!(!res.is_error);
    assert_eq!(res.file_outcomes.len(), 1);
    let first = res.file_outcomes[0].range.as_ref().unwrap();
    assert_eq!((first.start, first.end), (2, 4));
    assert_eq!(
        first.sha256,
        crate::session::store::activity::digest("two\nthree\nfour")
    );
    assert!(
        res.content
            .contains("=== a.txt | Line 2 to 4 ===\nL2: two\nL3: three\nL4: four")
    );
    assert!(ledger.has_read(&fs::canonicalize(env.2.join("a.txt")).unwrap()));

    // Start line only reads through EOF
    let eof_args = parse_args(&json!({ "path": "a.txt", "start_line": 4 })).unwrap();
    let eof_res = execute(
        &env.1,
        Some(&env.2.to_string_lossy()),
        &eof_args,
        &mut ledger,
    );
    assert!(!eof_res.is_error);
    assert!(
        eof_res
            .content
            .contains("=== a.txt | Line 4 to End Of File ===\nL4: four\nL5: five")
    );

    // Full read cap at 1,000 lines
    let big_args = parse_args(&json!({ "path": "big.txt" })).unwrap();
    let big_res = execute(
        &env.1,
        Some(&env.2.to_string_lossy()),
        &big_args,
        &mut ledger,
    );
    assert!(!big_res.is_error);
    assert_eq!(big_res.file_outcomes[0].range.as_ref().unwrap().end, 1000);
    assert!(
        big_res
            .content
            .contains("File is too big (1200 lines total)")
    );
    assert!(big_res.content.contains("L1000: row 1000"));

    // Binary rejected
    let bin_args = parse_args(&json!({ "path": "img.png" })).unwrap();
    let bin_res = execute(
        &env.1,
        Some(&env.2.to_string_lossy()),
        &bin_args,
        &mut ledger,
    );
    assert!(bin_res.is_error);
    assert_eq!(bin_res.file_outcomes[0].status, "failed");
    assert!(!ledger.has_read(&fs::canonicalize(env.2.join("img.png")).unwrap()));
}

#[test]
fn rejects_invalid_ranges_and_suggests_similar_missing_files() {
    let env = TempWs::new("missing");
    fs::write(env.2.join("config.toml"), "[package]\n").unwrap();

    assert!(parse_args(&json!({ "path": "config.toml", "start_line": 0 })).is_err());
    assert!(parse_args(&json!({ "path": "config.toml", "start_line": 5, "end_line": 2 })).is_err());
    assert!(parse_args(&json!({ "paths": ["config.toml"] })).is_err());

    let args = parse_args(&json!({ "path": "conifg.toml" })).unwrap();
    let mut ledger = ReadLedger::new();
    let res = execute(&env.1, Some(&env.2.to_string_lossy()), &args, &mut ledger);

    assert!(res.is_error);
    assert!(
        res.content
            .contains("=== ERROR: Read Failed (read_file) ===")
    );
    assert!(res.content.contains("Did you mean: config.toml?"));
}
