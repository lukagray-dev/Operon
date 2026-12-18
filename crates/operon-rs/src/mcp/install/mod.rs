//! Prepare local MCP servers without starting the connector process.

mod archive;
mod npm;

use std::{collections::BTreeMap, fs, path::PathBuf};

use serde::Serialize;

use crate::config::{
    ConfigStore,
    schema::{McpConfig, McpServerConfig, McpTransport},
};
use crate::error::{OperonError, Result};

pub use archive::import_archive;
pub use npm::install_npm;
pub(super) use npm::is_compatible_npm;

#[derive(Serialize)]
pub struct InstalledConnector {
    id: String,
    mcp: McpConfig,
}

fn invalid(message: &str) -> OperonError {
    OperonError::Validation(message.into())
}

fn connector_id(name: &str) -> String {
    let id = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(96)
        .collect::<String>();
    let id = id.trim_matches('_');
    if id.is_empty() {
        "local_mcp".into()
    } else {
        id.into()
    }
}

fn stdio(command: String, args: Vec<String>, env: BTreeMap<String, String>) -> McpServerConfig {
    McpServerConfig {
        enabled: false,
        transport: McpTransport::Stdio,
        command: Some(command),
        args: Some(args),
        env: Some(env),
        url: None,
        headers: None,
        inbound: None,
        presentation: None,
    }
}

async fn add_connectors(
    store: &ConfigStore,
    servers: Vec<(String, McpServerConfig)>,
) -> Result<InstalledConnector> {
    if servers.is_empty() {
        return Err(invalid(
            "This archive contains no compatible MCP connectors.",
        ));
    }
    let (mcp, ids) = store.add_mcp_servers(servers).await?;
    Ok(InstalledConnector {
        id: ids
            .into_iter()
            .next()
            .expect("saved at least one connector"),
        mcp,
    })
}

/// Each installer gets a fresh directory. Failed installs drop only their own
/// files. A successful config save transfers ownership to the user profile.
struct InstallDir {
    path: PathBuf,
    committed: bool,
}

impl InstallDir {
    async fn create(store: &ConfigStore) -> Result<Self> {
        let parent = store.paths().root().join("mcp").join("installed");
        tokio::fs::create_dir_all(&parent)
            .await
            .map_err(|err| OperonError::io(&parent, err))?;
        let parent = tokio::fs::canonicalize(&parent)
            .await
            .map_err(|err| OperonError::io(&parent, err))?;
        let path = crate::policy::strip_windows_verbatim_prefix(parent)
            .join(uuid::Uuid::new_v4().to_string());
        tokio::fs::create_dir(&path)
            .await
            .map_err(|err| OperonError::io(&path, err))?;
        Ok(Self {
            path,
            committed: false,
        })
    }

    async fn save(
        self,
        store: &ConfigStore,
        name: &str,
        connector: McpServerConfig,
    ) -> Result<InstalledConnector> {
        // Keep config commit and cleanup together even if the RPC disconnects.
        let store = store.clone();
        let id = connector_id(name);
        tokio::spawn(async move {
            let mut dir = self;
            let result = add_connectors(&store, vec![(id, connector)]).await?;
            dir.committed = true;
            Ok(result)
        })
        .await
        .map_err(|err| OperonError::Session(format!("MCP installation save failed: {err}")))?
    }
}

impl Drop for InstallDir {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(test)]
mod tests;
