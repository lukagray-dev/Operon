//! Summarize the tools available from the selected server.

pub(super) fn format(server_id: &str, names: &[&str]) -> String {
    if names.is_empty() {
        format!("{server_id} has no tools allowed by the current permissions.")
    } else {
        format!("Loaded {server_id}: {}", names.join(", "))
    }
}
