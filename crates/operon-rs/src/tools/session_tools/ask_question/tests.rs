//! Unit tests for `ask_question` schema, validation, and raw-text output.

use serde_json::json;

use super::args::{parse_args, tool_input_schema};
use super::executor::{format_resumed_answer, validate_request};

#[test]
fn schema_has_no_oneof_or_default_and_filters_other_option() {
    let schema = tool_input_schema();
    let s = serde_json::to_string(&schema).unwrap();
    assert!(!s.contains("oneOf"));
    assert!(!s.contains("\"default\""));

    let parsed = parse_args(&json!({
        "question": "Which approach should I use?",
        "options": ["Use approach A", "Other", "Use approach B", "   "]
    }))
    .unwrap();
    assert_eq!(parsed.question, "Which approach should I use?");
    assert_eq!(parsed.options, vec!["Use approach A", "Use approach B"]);

    let formatted = format_resumed_answer(&parsed, "Use approach B");
    assert_eq!(
        formatted,
        "=== User Answer ===\nQuestion: Which approach should I use?\nSelected: Use approach B"
    );
}

#[test]
fn rejects_empty_question_with_3_part_error_banner() {
    let err = validate_request(&json!({ "question": "   " })).unwrap_err();
    assert!(err.contains("=== ERROR: Invalid Arguments (ask_question) ==="));
    assert!(err.contains("What failed:"));
    assert!(err.contains("How to fix:"));
}
