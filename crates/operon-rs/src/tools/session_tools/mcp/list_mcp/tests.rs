//! Verify input validation and compact discovery output independently of the transport.

use serde_json::json;

use super::{ServerEntry, args, output};

#[test]
fn discovery_accepts_only_an_empty_object_and_omits_missing_descriptions() {
    assert!(args::validate(&json!({})).is_ok());
    assert!(args::validate(&json!({"server_id":"calendar"})).is_err());
    assert!(args::validate(&json!(null)).is_err());
    assert_eq!(
        output::format(vec![
            ServerEntry {
                server_id: "calendar".into(),
                description: Some("Calendar lookup".into())
            },
            ServerEntry {
                server_id: "files".into(),
                description: None
            },
        ]),
        "calendar — Calendar lookup\nfiles",
    );
}
