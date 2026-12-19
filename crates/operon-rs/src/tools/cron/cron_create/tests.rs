//! Argument and response contract checks for cron_create.

use super::super::parse;
use serde_json::json;

#[test]
fn validates_tool_contract() {
    let args: super::args::Args = parse(&json!({
        "name": "Daily brief", "prompt": "Summarize the workspace", "schedule": "0 9 * * *",
        "timezone": "Asia/Kolkata", "enabled": true
    }))
    .unwrap();
    assert_eq!(args.job.timezone, "Asia/Kolkata");
    assert!(parse::<super::args::Args>(&json!({"name": "Missing instructions"})).is_err());
}
