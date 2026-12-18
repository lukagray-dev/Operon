//! Format the server catalog without injecting tool schemas.

use super::ServerEntry;

pub(super) fn format(servers: Vec<ServerEntry>) -> String {
    if servers.is_empty() {
        return "No enabled MCP servers are configured.".into();
    }
    servers
        .into_iter()
        .map(|server| match server.description {
            Some(description) => format!("{} — {description}", server.server_id),
            None => server.server_id,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
