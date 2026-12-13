//! Unit tests for `browser_scroll`.

use serde_json::json;

use crate::tools::browser::{BrowserScrollDirection, BrowserScrollResult};

use super::args::parse_args;
use super::output::format_scroll_result;

#[test]
fn parses_scroll_directions_and_formats_output() {
    let args = parse_args(&json!({ "direction": "down", "ref": "[e2]" })).expect("valid");
    assert_eq!(args.direction, BrowserScrollDirection::Down);
    assert_eq!(args.r#ref.as_deref(), Some("e2"));

    assert!(parse_args(&json!({ "direction": "left" })).is_err());

    let text = format_scroll_result(&BrowserScrollResult {
        tab_id: 104,
        direction: BrowserScrollDirection::Down,
        y_offset: 840,
        scroll_height: 3120,
    });
    assert!(text.contains("=== Scrolled down on Tab 104 ==="));
    assert!(text.contains("Viewport offset: y=840px / scrollHeight=3120px"));
}
