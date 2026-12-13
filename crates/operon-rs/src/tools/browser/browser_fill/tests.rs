//! Unit tests for `browser_fill`.

use serde_json::json;

use crate::tools::browser::{BrowserFillFieldOutcome, BrowserFillResult};

use super::args::parse_args;
use super::output::format_fill_result;

#[test]
fn parses_batch_fields_and_formats_partial_outcomes() {
    let args = parse_args(&json!({
        "fields": [
            { "ref": "[e1]", "value": "Alex Mercer" },
            { "ref": "e3", "value": "Remote" }
        ]
    }))
    .expect("valid batch fill");
    assert_eq!(args.fields.len(), 2);
    assert_eq!(args.fields[0].r#ref, "e1");

    let (text, any_err) = format_fill_result(&BrowserFillResult {
        tab_id: 104,
        outcomes: vec![
            BrowserFillFieldOutcome {
                r#ref: "e1".into(),
                role: "textbox".into(),
                label: "Full Name".into(),
                ok: true,
                selected_value: None,
                error: None,
            },
            BrowserFillFieldOutcome {
                r#ref: "e3".into(),
                role: "combobox".into(),
                label: "Location".into(),
                ok: false,
                selected_value: None,
                error: Some("Element ref [e3] is stale".into()),
            },
        ],
    });
    assert!(any_err);
    assert!(text.contains("=== Filled 1 of 2 field(s) (Tab 104) ==="));
    assert!(text.contains("[OK] [e1] textbox \"Full Name\""));
    assert!(text.contains("[FAILED] [e3] combobox \"Location\": Element ref [e3] is stale"));
}
