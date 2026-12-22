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
    pub(in crate::mcp) id: String,
    pub(in crate::mcp) mcp: McpConfig,
}

pub(super) fn invalid(message: &str) -> OperonError {
    OperonError::Validation(message.into())
}

pub(in crate::mcp) fn connector_id(name: &str) -> String {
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
        skills: Vec::new(),
    }
}

async fn add_connectors(
    store: &ConfigStore,
    servers: Vec<(String, McpServerConfig)>,
) -> Result<InstalledConnector> {
    if servers.is_empty() {
        return Err(invalid(
            "This archive contains no compatible MCP connectors or skills.",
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
pub(in crate::mcp) struct InstallDir {
    pub(in crate::mcp) path: PathBuf,
    committed: bool,
}

impl InstallDir {
    pub(in crate::mcp) async fn create(store: &ConfigStore) -> Result<Self> {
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

    pub(in crate::mcp) async fn save(
        self,
        store: &ConfigStore,
        name: &str,
        connector: McpServerConfig,
    ) -> Result<InstalledConnector> {
        self.save_many(store, vec![(connector_id(name), connector)])
            .await
    }

    pub(in crate::mcp) fn commit(&mut self) {
        self.committed = true;
    }

    pub(in crate::mcp) async fn save_many(
        self,
        store: &ConfigStore,
        servers: Vec<(String, McpServerConfig)>,
    ) -> Result<InstalledConnector> {
        // Keep config commit and cleanup together even if the RPC disconnects.
        let store = store.clone();
        tokio::spawn(async move {
            let mut dir = self;
            let result = add_connectors(&store, servers).await?;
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
