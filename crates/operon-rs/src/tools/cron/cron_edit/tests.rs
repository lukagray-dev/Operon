//! Argument and response contract checks for cron_edit.

use super::super::parse;
use serde_json::json;

#[test]
fn validates_tool_contract() {
    let args: super::args::Args = parse(&json!({
        "id": "cron_daily", "name": "Daily brief", "prompt": "Summarize changes", "schedule": "0 9 * * 1-5",
        "timezone": "UTC", "enabled": false
    })).unwrap();
    assert_eq!(args.id, "cron_daily");
    assert!(!args.job.enabled);
    assert!(parse::<super::args::Args>(&json!({"enabled": false})).is_err());
}
