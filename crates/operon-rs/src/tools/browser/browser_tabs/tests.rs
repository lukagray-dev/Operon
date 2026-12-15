//! Unit tests for `browser_tabs`.

use serde_json::json;

use crate::tools::browser::BrowserTabsAction;

use super::args::parse_args;
use super::executor::execute;

#[tokio::test]
async fn parses_valid_tab_actions_and_rejects_unsafe_urls() {
    let list = parse_args(&json!({ "action": "list" })).expect("list");
    assert_eq!(list.action, BrowserTabsAction::List);

    let open =
        parse_args(&json!({ "action": "open", "url": "https://example.com/path" })).expect("open");
    assert_eq!(
        open.action,
        BrowserTabsAction::Open {
            url: "https://example.com/path".to_string()
        }
    );

    let bad_scheme =
        parse_args(&json!({ "action": "open", "url": "file:///etc/passwd" })).expect("shape");
    let res = execute(None, &bad_scheme).await;
    assert!(res.is_error);
    assert!(
        res.content
            .contains("=== ERROR: Invalid URL (browser_tabs) ===")
    );

    let missing_id = parse_args(&json!({ "action": "switch" }));
    assert!(missing_id.is_err());
}
