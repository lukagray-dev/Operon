//! Argument and response contract checks for cron_delete.

use super::super::parse;
use serde_json::json;

#[test]
fn validates_tool_contract() {
    let args: super::args::Args = parse(&json!({"id": "cron_daily"})).unwrap();
    assert_eq!(args.id, "cron_daily");
    assert!(parse::<super::args::Args>(&json!({})).is_err());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&super::output::format()).unwrap(),
        json!({"deleted": true})
    );
}
