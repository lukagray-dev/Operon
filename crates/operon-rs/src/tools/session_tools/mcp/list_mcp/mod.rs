//! Lightweight server discovery shared by the model and the input panel.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::Serialize;

use crate::config::schema::McpServerConfig;

/// Server metadata captured when a connector is tested or loaded.
#[derive(Default)]
pub(crate) struct Descriptions(
    pub(super) Mutex<BTreeMap<String, (McpServerConfig, Option<String>)>>,
);

impl std::fmt::Debug for Descriptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpDescriptions").finish_non_exhaustive()
    }
}

impl Descriptions {
    pub(super) fn remember(&self, id: &str, config: &McpServerConfig, description: Option<&str>) {
        // Keep discovery compact and each server on one line.
        let description = description
            .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "))
            .map(|value| value.chars().take(200).collect::<String>())
            .filter(|value| !value.is_empty());
        if let Ok(mut entries) = self.0.lock() {
            entries.insert(id.to_owned(), (config.clone(), description));
        }
    }
}

#[derive(Serialize)]
pub struct ServerEntry {
    pub server_id: String,
    pub description: Option<String>,
}

pub mod args;
pub mod executor;
mod output;

pub use executor::catalog;
pub(crate) use executor::execute;

#[cfg(test)]
mod tests;
