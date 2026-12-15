//! Unit tests for `subagent` validation and output formatting.

use serde_json::json;

use super::executor::validate_request;
use super::output::format_subagent_completed;

#[test]
fn validates_task_and_formats_completed_banner() {
    let args = validate_request(&json!({ "task": "Inspect src/lib.rs" })).unwrap();
    assert_eq!(args.title, "Inspect src/lib.rs");

    let err = validate_request(&json!({ "task": "   " })).unwrap_err();
    assert!(err.contains("=== ERROR: Invalid Arguments (subagent) ==="));

    let out = format_subagent_completed("sub_01ABC", "Found 2 modules.");
    assert_eq!(
        out,
        "=== Subagent Completed (sub_01ABC) ===\nFound 2 modules."
    );
}
