//! Browse saved plugin catalog sources as metadata and compatible MCP endpoints.

mod git;
mod source;

use std::time::Duration;

use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::Value;

use super::catalog::{
    CatalogHeader, CatalogPackage, CatalogPage, CatalogRemote, CatalogRepository, CatalogServer,
};
use crate::config::ConfigStore;
use crate::error::{OperonError, Result};
use source::{CatalogSource, invalid, relative_path};

const CATALOG_PATHS: &[&str] = &[
    ".agents/plugins/marketplace.json",
    ".claude-plugin/marketplace.json",
];
const PLUGIN_PATHS: &[&str] = &[
    "plugin.json",
    ".codex-plugin/plugin.json",
    ".claude-plugin/plugin.json",
];
const MCP_PATHS: &[&str] = &["mcp.json", ".mcp.json"];

struct ExternalGit<'a> {
    url: &'a str,
    reference: Option<&'a str>,
    root: String,
}

fn external_git(source: &Value) -> Option<ExternalGit<'_>> {
    let url = source["url"].as_str()?;
    // Catalog authors can choose a remote repository, but cannot request a
    // local file transport or invoke an SSH agent via this discovery action.
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    let root = match source["source"].as_str()? {
        "url" => String::new(),
        "git-subdir" => relative_path(source["path"].as_str()?)?,
        _ => return None,
    };
    let reference = source["sha"].as_str().or_else(|| source["ref"].as_str());
    if let Some(sha) = source["sha"].as_str()
        && (!matches!(sha.len(), 40 | 64) || !sha.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(ExternalGit {
        url,
        reference,
        root,
    })
}

#[derive(Deserialize)]
struct Marketplace {
    name: String,
    plugins: Vec<Value>,
}

#[derive(Deserialize)]
struct Plugin {
    name: String,
    source: Value,
    description: Option<String>,
    interface: Option<Interface>,
    policy: Option<Policy>,
}

#[derive(Deserialize)]
struct Interface {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct Policy {
    installation: Option<String>,
}

/// Resolve a source from saved settings so the UI passes only its identity.
pub async fn browse(
    store: &ConfigStore,
    source: &str,
    git_ref: Option<&str>,
) -> Result<CatalogPage> {
    browse_or_resolve(store, source, git_ref, None).await
}

/// Resolve only the repository the user chose. The expected URL prevents a
/// marketplace update from redirecting an already reviewed action elsewhere.
pub async fn resolve(
    store: &ConfigStore,
    source: &str,
    git_ref: Option<&str>,
    name: &str,
    expected_url: &str,
) -> Result<CatalogPage> {
    browse_or_resolve(store, source, git_ref, Some((name, expected_url))).await
}

async fn browse_or_resolve(
    store: &ConfigStore,
    source: &str,
    git_ref: Option<&str>,
    selected: Option<(&str, &str)>,
) -> Result<CatalogPage> {
    let settings = store.load_mcp().await?;
    let saved = settings
        .marketplaces
        .iter()
        .find(|item| item.source == source && item.git_ref.as_deref() == git_ref)
        .ok_or_else(|| invalid("Save this marketplace before browsing it."))?;
    let sparse = saved
        .sparse_paths
        .iter()
        .map(|path| {
            relative_path(path)
                .ok_or_else(|| invalid("Sparse paths must stay within the marketplace root."))
        })
        .collect::<Result<Vec<_>>>()?;
    tokio::time::timeout(Duration::from_secs(75), async {
        let source = CatalogSource::open(store.paths(), saved).await?;
        let metadata = first_json(&source, "", CATALOG_PATHS)
            .await?
            .ok_or_else(|| {
                invalid("No marketplace.json was found in .agents/plugins or .claude-plugin.")
            })?;
        let marketplace: Marketplace = serde_json::from_value(metadata)
            .map_err(|err| OperonError::json("marketplace index", err))?;
        if marketplace.plugins.len() > 512 {
            return Err(invalid(
                "This marketplace contains more than 512 plugin entries.",
            ));
        }
        let mut plugins = marketplace
            .plugins
            .into_iter()
            .filter_map(|entry| serde_json::from_value::<Plugin>(entry).ok());
        if let Some((name, expected_url)) = selected {
            let plugin = plugins
                .find(|plugin| format!("{}/{}", marketplace.name, plugin.name) == name)
                .ok_or_else(|| invalid("This plugin is no longer in the marketplace."))?;
            if plugin
                .policy
                .as_ref()
                .and_then(|policy| policy.installation.as_deref())
                == Some("NOT_AVAILABLE")
            {
                return Err(invalid("This plugin is unavailable in the marketplace."));
            }
            let git = external_git(&plugin.source)
                .filter(|git| git.url == expected_url)
                .ok_or_else(|| {
                    invalid("The plugin repository changed. Refresh Browse and try again.")
                })?;
            let tree =
                CatalogSource::Git(git::GitTree::fetch(git.url, git.reference, false).await?);
            let root = git.root;
            let mut listing = listing_metadata(&marketplace.name, plugin);
            populate_endpoints(&tree, &root, &mut listing).await;
            return Ok(CatalogPage {
                servers: vec![listing],
                next_cursor: None,
            });
        }
        // Resolve a few package manifests concurrently while preserving catalog order.
        let servers = stream::iter(plugins)
            .map(|plugin| plugin_listing(&source, &marketplace.name, &sparse, plugin))
            .buffered(8)
            .collect()
            .await;
        Ok(CatalogPage {
            servers,
            next_cursor: None,
        })
    })
    .await
    .map_err(|_| OperonError::Session("Marketplace loading timed out.".into()))?
}

async fn first_json(
    source: &CatalogSource,
    root: &str,
    candidates: &[&str],
) -> Result<Option<Value>> {
    for candidate in candidates {
        let path = if root.is_empty() {
            (*candidate).into()
        } else {
            format!("{root}/{candidate}")
        };
        if let Some(bytes) = source.read(&path).await? {
            return serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|err| OperonError::json(path, err));
        }
    }
    Ok(None)
}

async fn plugin_listing(
    source: &CatalogSource,
    marketplace: &str,
    sparse: &[String],
    plugin: Plugin,
) -> CatalogServer {
    let raw_source = plugin.source.clone();
    let unavailable = plugin
        .policy
        .as_ref()
        .and_then(|policy| policy.installation.as_deref())
        == Some("NOT_AVAILABLE");
    let mut listing = listing_metadata(marketplace, plugin);
    if unavailable {
        listing.setup = Some("Unavailable in this marketplace".into());
        return listing;
    }
    let local_path = raw_source.as_str().or_else(|| {
        (raw_source["source"].as_str() == Some("local"))
            .then(|| raw_source["path"].as_str())
            .flatten()
    });
    let Some(local_path) = local_path else {
        if let Some(git) = external_git(&raw_source) {
            listing.external_git = Some(git.url.into());
        } else if let Some(identifier) = raw_source["package"].as_str() {
            listing.packages.push(CatalogPackage {
                identifier: identifier.into(),
                registry_type: "npm".into(),
                ..Default::default()
            });
        } else {
            listing.setup = Some("External plugin source · manual setup".into());
        }
        return listing;
    };
    let Some(root) = relative_path(local_path) else {
        listing.setup = Some("Invalid plugin path".into());
        return listing;
    };
    if !sparse.is_empty()
        && !sparse.iter().any(|path| {
            path.is_empty()
                || root == *path
                || root.starts_with(&format!("{path}/"))
                || path.starts_with(&format!("{root}/"))
        })
    {
        listing.setup = Some("Outside the marketplace’s sparse paths".into());
        return listing;
    }

    populate_endpoints(source, &root, &mut listing).await;
    listing
}

fn listing_metadata(marketplace: &str, plugin: Plugin) -> CatalogServer {
    CatalogServer {
        name: format!("{marketplace}/{}", plugin.name),
        title: plugin
            .interface
            .and_then(|entry| entry.display_name)
            .or(Some(plugin.name)),
        description: plugin.description.unwrap_or_default(),
        version: None,
        website: None,
        icon: None,
        repository: None,
        marketplace: Some(marketplace.into()),
        remotes: Vec::new(),
        packages: Vec::new(),
        setup: None,
        external_git: None,
    }
}

async fn populate_endpoints(source: &CatalogSource, root: &str, listing: &mut CatalogServer) {
    let info = first_json(source, root, PLUGIN_PATHS).await.ok().flatten();
    if let Some(manifest) = &info {
        if let Some(title) = manifest["interface"]["displayName"].as_str() {
            listing.title = Some(title.into());
        }
        if listing.description.is_empty() {
            listing.description = manifest["description"].as_str().unwrap_or_default().into();
        }
        listing.version = manifest["version"].as_str().map(str::to_owned);
        listing.website = manifest["homepage"].as_str().map(str::to_owned);
        listing.repository = manifest["repository"]
            .as_str()
            .or_else(|| manifest["repository"]["url"].as_str())
            .map(|url| CatalogRepository { url: url.into() });
        if let Some(raw) = super::icons::plugin_icon(manifest) {
            listing.icon = super::icons::declared_icon(raw);
            if listing.icon.is_none()
                && let Some(path) = relative_path(raw).filter(|path| !path.is_empty())
            {
                // Use the same path boundary as the rest of the Git/local
                // metadata and limit the image before putting it on the wire.
                let asset = if root.is_empty() {
                    path
                } else {
                    format!("{root}/{path}")
                };
                listing.icon = source
                    .read(&asset)
                    .await
                    .ok()
                    .flatten()
                    .as_deref()
                    .and_then(super::icons::image_data);
            }
        }
    }
    let config = match info
        .as_ref()
        .and_then(|manifest| manifest.get("mcpServers"))
    {
        Some(Value::Object(_)) => Ok(info),
        Some(Value::String(path)) => match relative_path(path).filter(|path| !path.is_empty()) {
            Some(path) => first_json(source, root, &[&path]).await,
            None => Err(invalid(
                "Plugin MCP configuration must stay inside the plugin directory.",
            )),
        },
        _ => first_json(source, root, MCP_PATHS).await,
    };
    match config {
        Ok(Some(config)) => {
            if let Some(servers) = config["mcpServers"].as_object() {
                for server in servers.values() {
                    if let Some(remote) = remote_endpoint(server) {
                        listing.remotes.push(remote);
                    }
                }
            }
            if listing.remotes.is_empty() {
                listing.setup = Some("MCP configuration requires manual setup".into());
            }
        }
        Ok(None) => listing.setup = Some("No bundled MCP configuration".into()),
        Err(_) => listing.setup = Some("Couldn’t read this plugin’s MCP configuration".into()),
    }
}

pub(super) fn remote_endpoint(server: &Value) -> Option<CatalogRemote> {
    let url = server["url"].as_str()?;
    let transport = server["type"].as_str().unwrap_or("streamable-http");
    if !matches!(transport, "http" | "streamable-http") {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
        || url.contains(['{', '}'])
        || url.to_ascii_lowercase().contains("%7b")
        || url.to_ascii_lowercase().contains("%7d")
    {
        return None;
    }
    let headers = server["headers"]
        .as_object()
        .into_iter()
        .flat_map(|map| map.keys())
        .map(|name| CatalogHeader {
            name: name.clone(),
            required: true,
        })
        .collect();
    Some(CatalogRemote {
        transport: "streamable-http".into(),
        url: url.into(),
        headers,
    })
}

#[cfg(test)]
mod tests;
