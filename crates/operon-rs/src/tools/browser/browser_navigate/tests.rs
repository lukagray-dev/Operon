//! Unit tests for `browser_navigate`.

use serde_json::json;

use super::args::parse_args;
use super::executor::execute;

#[tokio::test]
async fn rejects_disallowed_schemes_with_invalid_url_banner() {
    for bad in [
        "file:///C:/Windows/System32/drivers/etc/hosts",
        "chrome://settings",
        "javascript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
    ] {
        let parsed = parse_args(&json!({ "action": "goto", "url": bad })).expect("shape valid");
        let outcome = execute(None, &parsed).await;
        assert!(outcome.is_error, "expected error for {bad}");
        assert!(
            outcome
                .content
                .contains("=== ERROR: Invalid URL (browser_navigate) ==="),
            "unexpected banner for {bad}: {}",
            outcome.content
        );
    }
}
