//! Unit tests for `browser_click`.

use serde_json::json;

use crate::tools::browser::{BrowserClickResult, BrowserErrorKind, BrowserHostError};

use super::args::parse_args;
use super::error::format_click_error;
use super::output::format_click_result;

#[test]
fn normalizes_refs_and_formats_stale_error_banner() {
    let parsed = parse_args(&json!({ "ref": "[e12]", "press_enter": true })).expect("valid");
    assert_eq!(parsed.r#ref, "e12");
    assert!(parsed.press_enter);

    assert!(parse_args(&json!({ "ref": "button_1" })).is_err());

    let banner = format_click_error(&BrowserHostError::new(
        BrowserErrorKind::StaleElementRef,
        "Element [e12] is detached.",
    ));
    assert!(banner.contains("=== ERROR: Stale Element Ref (browser_click) ==="));
    assert!(banner.contains("browser_snapshot"));

    let ok = format_click_result(&BrowserClickResult {
        tab_id: 104,
        r#ref: "e5".into(),
        role: "button".into(),
        label: "Submit Application".into(),
        current_url: "https://jobs.example.com/apply/42/confirmation".into(),
    });
    assert!(ok.contains("=== Clicked [e5] button \"Submit Application\" (Tab 104) ==="));
}
