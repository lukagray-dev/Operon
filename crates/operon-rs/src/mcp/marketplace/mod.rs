//! Browse saved plugin catalog sources as metadata and compatible MCP endpoints.

mod git;
mod source;

use std::time::Duration;

use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::Value;

use super::catalog::{
    CatalogHeader, CatalogPackage, CatalogPage, CatalogRemote, CatalogRepository, CatalogServer,
    CatalogSkill,
};
use super::install::{InstallDir, InstalledConnector, connector_id};
use crate::config::{
    ConfigStore,
    schema::{McpPresentation, McpServerConfig, McpTransport},
};
use crate::error::{OperonError, Result};
use source::{CatalogSource, invalid, relative_path};

const MAX_SKILL_FILES: usize = 500;
const MAX_SKILL_BYTES: usize = 16 * 1024 * 1024;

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

async fn find_marketplace_source(
    store: &ConfigStore,
    source: &str,
    git_ref: Option<&str>,
) -> Result<crate::config::schema::mcp::McpMarketplaceSource> {
    let settings = store.load_mcp().await?;
    if let Some(saved) = settings
        .marketplaces
        .into_iter()
        .find(|item| item.source == source && item.git_ref.as_deref() == git_ref)
    {
        return Ok(saved);
    }
    if source == crate::config::schema::mcp::DEFAULT_MARKETPLACE_SOURCE && git_ref.is_none() {
        return Ok(crate::config::schema::mcp::McpMarketplaceSource {
            source: source.to_owned(),
            kind: Some(crate::config::schema::mcp::McpMarketplaceKind::Git),
            git_ref: None,
            sparse_paths: Vec::new(),
        });
    }
    Err(invalid("Save this marketplace before browsing it."))
}

async fn browse_or_resolve(
    store: &ConfigStore,
    source: &str,
    git_ref: Option<&str>,
    selected: Option<(&str, &str)>,
) -> Result<CatalogPage> {
    let saved = find_marketplace_source(store, source, git_ref).await?;
    let sparse = saved
        .sparse_paths
        .iter()
        .map(|path| {
            relative_path(path)
                .ok_or_else(|| invalid("Sparse paths must stay within the marketplace root."))
        })
        .collect::<Result<Vec<_>>>()?;
    tokio::time::timeout(Duration::from_secs(75), async {
        let source = CatalogSource::open(store.paths(), &saved).await?;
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

/// Install a marketplace plugin's remote MCP connector(s) and/or bundled `skills/`.
///
/// For external Git plugins, `expected_url` guards against a marketplace update
/// redirecting a reviewed install to a different repository.
pub async fn install_plugin(
    store: &ConfigStore,
    source: &str,
    git_ref: Option<&str>,
    name: &str,
    expected_url: Option<&str>,
) -> Result<InstalledConnector> {
    let saved = find_marketplace_source(store, source, git_ref).await?;
    let sparse = saved
        .sparse_paths
        .iter()
        .map(|path| {
            relative_path(path)
                .ok_or_else(|| invalid("Sparse paths must stay within the marketplace root."))
        })
        .collect::<Result<Vec<_>>>()?;

    let (tree, root, listing) = tokio::time::timeout(Duration::from_secs(90), async {
        let catalog_source = CatalogSource::open(store.paths(), &saved).await?;
        let metadata = first_json(&catalog_source, "", CATALOG_PATHS)
            .await?
            .ok_or_else(|| {
                invalid("No marketplace.json was found in .agents/plugins or .claude-plugin.")
            })?;
        let marketplace: Marketplace = serde_json::from_value(metadata)
            .map_err(|err| OperonError::json("marketplace index", err))?;
        let plugin = marketplace
            .plugins
            .into_iter()
            .filter_map(|entry| serde_json::from_value::<Plugin>(entry).ok())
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
        let raw_source = plugin.source.clone();
        let (active_source, root) = if let Some(url) = expected_url {
            let git = external_git(&raw_source)
                .filter(|git| git.url == url)
                .ok_or_else(|| {
                    invalid("The plugin repository changed. Refresh Browse and try again.")
                })?;
            let tree =
                CatalogSource::Git(git::GitTree::fetch(git.url, git.reference, false).await?);
            (tree, git.root)
        } else {
            let local_path = raw_source
                .as_str()
                .or_else(|| {
                    (raw_source["source"].as_str() == Some("local"))
                        .then(|| raw_source["path"].as_str())
                        .flatten()
                })
                .ok_or_else(|| invalid("This plugin requires an external repository URL."))?;
            let root = relative_path(local_path)
                .ok_or_else(|| invalid("Invalid plugin path in marketplace index."))?;
            if !sparse.is_empty()
                && !sparse.iter().any(|path| {
                    path.is_empty()
                        || root == *path
                        || root.starts_with(&format!("{path}/"))
                        || path.starts_with(&format!("{root}/"))
                })
            {
                return Err(invalid(
                    "This plugin is outside the marketplace's sparse paths.",
                ));
            }
            (catalog_source, root)
        };
        let mut listing = listing_metadata(&marketplace.name, plugin);
        populate_endpoints(&active_source, &root, &mut listing).await;
        Ok::<_, OperonError>((active_source, root, listing))
    })
    .await
    .map_err(|_| OperonError::Session("Marketplace plugin install timed out.".into()))??;

    let dir = InstallDir::create(store).await?;
    let skills = materialize_skills(&tree, &root, &dir.path).await?;
    let presentation = McpPresentation {
        title: listing.title.clone(),
        description: (!listing.description.is_empty()).then(|| listing.description.clone()),
        source: listing.marketplace.clone().or_else(|| Some("Marketplace".into())),
        version: listing.version.clone(),
        website: listing.website.clone(),
        repository: listing.repository.as_ref().map(|entry| entry.url.clone()),
        icon: listing.icon.clone(),
    };

    let mut servers = Vec::new();
    for (idx, remote) in listing.remotes.into_iter().enumerate() {
        let base_id = if idx == 0 {
            connector_id(&listing.name)
        } else {
            connector_id(&format!("{}_{}", listing.name, idx + 1))
        };
        servers.push((
            base_id,
            McpServerConfig {
                enabled: false,
                transport: McpTransport::Http,
                command: None,
                args: None,
                env: None,
                url: Some(remote.url),
                headers: Some(
                    remote
                        .headers
                        .into_iter()
                        .map(|header| (header.name, String::new()))
                        .collect(),
                ),
                inbound: None,
                presentation: Some(presentation.clone()),
                skills: skills.clone(),
            },
        ));
    }

    if servers.is_empty() && !skills.is_empty() {
        servers.push((
            connector_id(&listing.name),
            McpServerConfig {
                enabled: true,
                transport: McpTransport::Skills,
                command: None,
                args: None,
                env: None,
                url: None,
                headers: None,
                inbound: None,
                presentation: Some(presentation),
                skills,
            },
        ));
    }

    if servers.is_empty() {
        return Err(invalid(
            "This plugin has no compatible MCP connectors or skills to install.",
        ));
    }

    dir.save_many(store, servers).await
}

async fn materialize_skills(
    source: &CatalogSource,
    root: &str,
    install_root: &std::path::Path,
) -> Result<Vec<crate::config::schema::McpSkillConfig>> {
    let prefix = if root.is_empty() {
        "skills".to_string()
    } else {
        format!("{root}/skills")
    };
    let entries = source.list_prefix(&prefix).await?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    if entries.len() > MAX_SKILL_FILES {
        return Err(invalid(
            "This plugin contains too many files under skills/ (limit: 500).",
        ));
    }
    let strip = format!("{prefix}/");
    let mut total_bytes: usize = 0;
    for entry in entries {
        let Some(rel_under_skills) = entry.strip_prefix(&strip) else {
            continue;
        };
        let Some(safe_rel) = relative_path(rel_under_skills).filter(|p| !p.is_empty()) else {
            continue;
        };
        let Some(bytes) = source.read(&entry).await? else {
            continue;
        };
        total_bytes = total_bytes
            .checked_add(bytes.len())
            .filter(|&sum| sum <= MAX_SKILL_BYTES)
            .ok_or_else(|| invalid("Plugin skills exceed the 16 MiB size limit."))?;
        let target = install_root.join("skills").join(safe_rel);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|err| OperonError::io(parent, err))?;
        }
        tokio::fs::write(&target, bytes)
            .await
            .map_err(|err| OperonError::io(&target, err))?;
    }
    Ok(super::skills::discover_skills(&install_root.join("skills")))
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
        health: None,
        remotes: Vec::new(),
        packages: Vec::new(),
        setup: None,
        external_git: None,
        skills: Vec::new(),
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
    let skills_prefix = if root.is_empty() {
        "skills".to_string()
    } else {
        format!("{root}/skills")
    };
    if let Ok(files) = source.list_prefix(&skills_prefix).await {
        let strip = format!("{skills_prefix}/");
        for file in files {
            let Some(rel) = file.strip_prefix(&strip) else {
                continue;
            };
            let parts: Vec<&str> = rel.split('/').collect();
            if parts.len() == 2 && parts[1] == "SKILL.md" {
                let Ok(Some(bytes)) = source.read(&file).await else {
                    continue;
                };
                let parsed = super::skills::parse_skill_frontmatter(&String::from_utf8_lossy(&bytes));
                let folder = parts[0];
                listing.skills.push(CatalogSkill {
                    name: parsed
                        .name
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| folder.to_string()),
                    description: if parsed.description.is_empty() {
                        format!("Skill instructions in {folder}/SKILL.md.")
                    } else {
                        parsed.description
                    },
                });
            }
        }
    }
    if listing.remotes.is_empty() && !listing.skills.is_empty() {
        listing.setup = Some("Skills-only plugin".into());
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
