//! Serialize successful cron_delete results as structured tool text.

pub(super) fn format() -> String {
    serde_json::to_string(&serde_json::json!({ "deleted": true }))
        .expect("Schedule output contains serializable fields")
}
