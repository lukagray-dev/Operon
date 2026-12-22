//! Read public MCP catalog metadata. Browsing never connects to a listed server.

use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};

use crate::error::{OperonError, Result};

const REGISTRY_URL: &str = "https://registry.modelcontextprotocol.io/v0.1/servers";
const PAGE_SIZE: u8 = 30;

#[derive(Deserialize)]
struct RegistryPage {
    servers: Vec<RegistryRecord>,
    metadata: RegistryMetadata,
}

#[derive(Deserialize)]
struct RegistryMetadata {
    #[serde(rename = "nextCursor")]
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct RegistryRecord {
    server: CatalogServer,
    #[serde(rename = "_meta")]
    meta: OfficialMetadata,
}

#[derive(Deserialize)]
struct OfficialMetadata {
    #[serde(rename = "io.modelcontextprotocol.registry/official")]
    official: OfficialStatus,
}

#[derive(Deserialize)]
struct OfficialStatus {
    status: String,
    #[serde(rename = "publishedAt")]
    published_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Display and setup metadata for one active listing.
#[derive(Deserialize, Serialize)]
pub struct CatalogServer {
    pub(super) name: String,
    pub(super) title: Option<String>,
    pub(super) description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) version: Option<String>,
    #[serde(
        rename(deserialize = "websiteUrl"),
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) website: Option<String>,
    #[serde(
        rename(deserialize = "icons"),
        default,
        deserialize_with = "super::icons::registry_icon",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) repository: Option<CatalogRepository>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) marketplace: Option<String>,
    #[serde(default)]
    pub(super) remotes: Vec<CatalogRemote>,
    #[serde(default)]
    pub(super) packages: Vec<CatalogPackage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) setup: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) external_git: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) skills: Vec<CatalogSkill>,
}

/// Preview metadata for a skill bundled inside a marketplace plugin.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct CatalogSkill {
    pub(super) name: String,
    pub(super) description: String,
}

/// Only the public repository link is used by the connector overview.
#[derive(Deserialize, Serialize)]
pub(super) struct CatalogRepository {
    pub(super) url: String,
}

#[derive(Deserialize, Serialize)]
pub(super) struct CatalogRemote {
    #[serde(rename = "type")]
    pub(super) transport: String,
    pub(super) url: String,
    #[serde(default)]
    pub(super) headers: Vec<CatalogHeader>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct CatalogHeader {
    pub(super) name: String,
    #[serde(rename(deserialize = "isRequired"), default)]
    pub(super) required: bool,
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct CatalogPackage {
    pub(super) identifier: String,
    #[serde(rename(deserialize = "registryType"))]
    pub(super) registry_type: String,
    #[serde(default)]
    pub(super) version: Option<String>,
    // Only the daemon uses upstream launch metadata. The UI receives a
    // compatibility flag, never instructions it could send back as commands.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[serde(default, skip_serializing)]
    #[serde(rename(deserialize = "registryBaseUrl"))]
    pub(super) registry_base_url: Option<String>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[serde(default, skip_serializing)]
    pub(super) transport: serde_json::Value,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[serde(rename(deserialize = "runtimeArguments"), default, skip_serializing)]
    pub(super) runtime_arguments: Vec<serde_json::Value>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[serde(rename(deserialize = "runtimeHint"), default, skip_serializing)]
    pub(super) runtime_hint: Option<String>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[serde(rename(deserialize = "packageArguments"), default, skip_serializing)]
    pub(super) package_arguments: Vec<serde_json::Value>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[serde(
        rename(deserialize = "environmentVariables"),
        default,
        skip_serializing
    )]
    pub(super) environment_variables: Vec<serde_json::Value>,
    #[serde(skip_deserializing)]
    pub(super) installable: bool,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) async fn npm_listing(client: &reqwest::Client, name: &str) -> Result<CatalogServer> {
    if name.is_empty() || name.len() > 512 {
        return Err(OperonError::Validation(
            "Invalid MCP Registry server name.".into(),
        ));
    }
    let mut url = url::Url::parse(REGISTRY_URL).expect("fixed Registry URL");
    url.path_segments_mut()
        .expect("HTTPS URL")
        .push(name)
        .push("versions")
        .push("latest");
    let record = client
        .get(url)
        .timeout(Duration::from_secs(12))
        .send()
        .await?
        .error_for_status()?
        .json::<RegistryRecord>()
        .await?;
    active_listing(client, record)
        .await?
        .filter(|entry| entry.name == name)
        .ok_or_else(|| {
            OperonError::Validation("This MCP Registry listing is no longer active.".into())
        })
}

#[derive(Serialize)]
pub struct CatalogPage {
    pub(super) servers: Vec<CatalogServer>,
    pub(super) next_cursor: Option<String>,
}

/// A deprecated latest version can still have active versions in its history.
/// Walk that history only for those names and choose by publication time.
async fn active_listing(
    client: &reqwest::Client,
    record: RegistryRecord,
) -> Result<Option<CatalogServer>> {
    match record.meta.official.status.as_str() {
        "active" => return Ok(Some(record.server)),
        "deprecated" => {}
        _ => return Ok(None),
    }
    let mut history_url = url::Url::parse(REGISTRY_URL).expect("fixed Registry URL");
    history_url
        .path_segments_mut()
        .expect("HTTPS URL")
        .push(&record.server.name)
        .push("versions");
    let mut cursor: Option<String> = None;
    let mut best = None::<RegistryRecord>;
    loop {
        let mut url = history_url.clone();
        url.query_pairs_mut().append_pair("limit", "100");
        if let Some(previous) = &cursor {
            url.query_pairs_mut().append_pair("cursor", previous);
        }
        let page = client
            .get(url)
            .timeout(Duration::from_secs(12))
            .send()
            .await?
            .error_for_status()?
            .json::<RegistryPage>()
            .await?;
        for candidate in page.servers {
            if candidate.meta.official.status == "active"
                && best.as_ref().is_none_or(|current| {
                    candidate.meta.official.published_at > current.meta.official.published_at
                })
            {
                best = Some(candidate);
            }
        }
        match page.metadata.next_cursor.filter(|value| !value.is_empty()) {
            Some(next) if cursor.as_ref() != Some(&next) => cursor = Some(next),
            _ => return Ok(best.map(|entry| entry.server)),
        }
    }
}

/// Query one page of current listings. The caller passes the previous cursor
/// unchanged and retains the same search when requesting the next page.
pub async fn browse(
    client: &reqwest::Client,
    search: &str,
    cursor: Option<&str>,
) -> Result<CatalogPage> {
    let search = search.trim();
    if !search.is_empty() && search.chars().count() < 3 {
        return Err(OperonError::Validation(
            "Enter at least three characters to search the MCP Registry.".into(),
        ));
    }
    if search.len() > 512 || cursor.is_some_and(|value| value.len() > 4096) {
        return Err(OperonError::Validation(
            "Registry search or cursor is too long.".into(),
        ));
    }
    let mut url = url::Url::parse(REGISTRY_URL).expect("fixed Registry URL");
    url.query_pairs_mut()
        .append_pair("version", "latest")
        .append_pair("limit", &PAGE_SIZE.to_string());
    if !search.is_empty() {
        url.query_pairs_mut().append_pair("search", search);
    }
    if let Some(cursor) = cursor {
        url.query_pairs_mut().append_pair("cursor", cursor);
    }
    let page = client
        .get(url)
        .timeout(Duration::from_secs(12))
        .send()
        .await?
        .error_for_status()?
        .json::<RegistryPage>()
        .await?;
    // Preserve upstream ordering while checking a few version histories concurrently.
    let servers = tokio::time::timeout(Duration::from_secs(16), async {
        stream::iter(page.servers)
            .map(|entry| active_listing(client, entry))
            .buffered(4)
            .try_filter_map(|entry| async {
                Ok(entry.map(|server| {
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    {
                        let mut server = server;
                        for package in &mut server.packages {
                            package.installable = super::install::is_compatible_npm(package);
                        }
                        server
                    }
                    #[cfg(any(target_os = "android", target_os = "ios"))]
                    server
                }))
            })
            .try_collect()
            .await
    })
    .await
    .map_err(|_| OperonError::Session("MCP Registry version lookup timed out.".into()))??;
    Ok(CatalogPage {
        servers,
        // Pages with zero eligible listings can still carry the next upstream cursor.
        next_cursor: page
            .metadata
            .next_cursor
            .filter(|cursor| !cursor.is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preserves_setup_options_and_excludes_deleted_records() {
        let official = |status| {
            serde_json::json!({
                "io.modelcontextprotocol.registry/official": {"status": status}
            })
        };
        let page = serde_json::from_value::<RegistryPage>(serde_json::json!({
            "servers": [
                {"server":{"name":"example/remote","description":"Remote","remotes":[
                    {"type":"streamable-http","url":"https://example.com/mcp","headers":[{"name":"Authorization","isRequired":true}]}
                ]}, "_meta":official("active")},
                {"server":{"name":"example/local","description":"Package","packages":[{"registryType":"npm","identifier":"example"}]}, "_meta":official("active")},
                {"server":{"name":"example/old","description":"Deleted"}, "_meta":official("deleted")}
            ],
            "metadata":{"nextCursor":"opaque-cursor","count":3}
        })).unwrap();
        let client = reqwest::Client::new();
        let mut servers = Vec::new();
        for record in page.servers {
            if let Some(server) = active_listing(&client, record).await.unwrap() {
                servers.push(server);
            }
        }
        let response = serde_json::to_value(CatalogPage {
            servers,
            next_cursor: page.metadata.next_cursor,
        })
        .unwrap();
        assert_eq!(response["servers"].as_array().unwrap().len(), 2);
        assert_eq!(
            response["servers"][0]["remotes"][0]["headers"][0]["required"],
            true
        );
        assert_eq!(
            response["servers"][1]["packages"][0]["identifier"],
            "example"
        );
        assert_eq!(response["next_cursor"], "opaque-cursor");
    }
}
