//! Argument and response contract checks for cron_list.

use serde_json::json;

#[test]
fn validates_tool_contract() {
    assert_eq!(super::args::tool_input_schema()["required"], json!([]));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&super::output::format(&[])).unwrap(),
        json!([])
    );
}
