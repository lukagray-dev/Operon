//! Read public MCP catalog metadata. Browsing never connects to a listed server.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::RwLock;

use crate::config::schema::mcp::{DEFAULT_REGISTRY_URL, OFFICIAL_REGISTRY_URL};
use crate::error::{OperonError, Result};

const PAGE_SIZE: u8 = 30;
const STATIC_CACHE_TTL: Duration = Duration::from_secs(300);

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
    #[serde(rename = "io.o-hub/health", default)]
    ohub_health: Option<OhubHealthMeta>,
}

#[derive(Deserialize)]
struct OhubHealthMeta {
    status: Option<String>,
}

#[derive(Deserialize)]
struct OfficialStatus {
    status: String,
    #[serde(rename = "publishedAt")]
    published_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Clone, Deserialize)]
struct StaticRegistryMeta {
    format: String,
    pages_template: String,
    search_index: String,
    latest_template: String,
}

#[derive(Clone, Deserialize)]
struct SearchIndexEntry {
    k: String,
    n: String,
    #[serde(default)]
    t: String,
    #[serde(default)]
    d: String,
}

#[derive(Clone)]
struct CachedStaticMeta {
    fetched_at: Instant,
    meta: StaticRegistryMeta,
}

#[derive(Clone)]
struct CachedSearchIndex {
    fetched_at: Instant,
    entries: Vec<SearchIndexEntry>,
}

fn static_meta_cache() -> &'static RwLock<HashMap<String, CachedStaticMeta>> {
    static CACHE: OnceLock<RwLock<HashMap<String, CachedStaticMeta>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn static_index_cache() -> &'static RwLock<HashMap<String, CachedSearchIndex>> {
    static CACHE: OnceLock<RwLock<HashMap<String, CachedSearchIndex>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Human-friendly source label saved in connector metadata.
pub fn registry_source_label(registry_url: &str) -> String {
    let trimmed = registry_url.trim();
    if trimmed == DEFAULT_REGISTRY_URL {
        return "O-Hub".into();
    }
    if trimmed == OFFICIAL_REGISTRY_URL {
        return "Official MCP Registry".into();
    }
    url::Url::parse(trimmed)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "Custom Registry".into())
}

/// Validate a registry URL so custom sources cannot use local or credentialed URLs.
pub fn validate_registry_url(raw: &str) -> Result<url::Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(OperonError::Validation(
            "Enter a valid HTTPS MCP Registry URL.".into(),
        ));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| OperonError::Validation("Enter a valid HTTPS MCP Registry URL.".into()))?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(OperonError::Validation(
            "MCP Registry URLs must use HTTPS without credentials or fragments.".into(),
        ));
    }
    Ok(parsed)
}

fn is_static_registry_url(url: &url::Url) -> bool {
    let path = url.path();
    path.ends_with("/meta.json") || path == "/meta.json"
}

fn server_key(name: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(name.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Resolve a relative static artifact path from `meta.json` while keeping the same origin.
fn resolve_static_asset(meta_url: &url::Url, relative: &str) -> Result<url::Url> {
    if relative.is_empty()
        || relative.starts_with('/')
        || relative.contains(['\\', '?'])
        || relative.contains("..")
    {
        return Err(OperonError::Validation(
            "Static registry metadata contains an invalid relative path.".into(),
        ));
    }
    let joined = meta_url.join(relative).map_err(|_| {
        OperonError::Validation("Static registry metadata contains an invalid URL.".into())
    })?;
    if joined.scheme() != meta_url.scheme()
        || joined.host_str() != meta_url.host_str()
        || joined.port() != meta_url.port()
    {
        return Err(OperonError::Validation(
            "Static registry metadata must stay on the same origin.".into(),
        ));
    }
    Ok(joined)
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) health: Option<String>,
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

fn finalize_server(record: RegistryRecord) -> CatalogServer {
    let mut server = record.server;
    if let Some(health) = record.meta.ohub_health {
        server.health = health.status;
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    for package in &mut server.packages {
        package.installable = super::install::is_compatible_npm(package);
    }
    server
}

async fn load_static_meta(client: &reqwest::Client, meta_url: &url::Url) -> Result<StaticRegistryMeta> {
    let key = meta_url.as_str().to_owned();
    if let Some(cached) = static_meta_cache().read().await.get(&key)
        && cached.fetched_at.elapsed() < STATIC_CACHE_TTL
    {
        return Ok(cached.meta.clone());
    }
    let meta = client
        .get(meta_url.clone())
        .timeout(Duration::from_secs(12))
        .send()
        .await?
        .error_for_status()?
        .json::<StaticRegistryMeta>()
        .await?;
    if meta.format != "o-hub-registry/v1" {
        return Err(OperonError::Validation(
            "Unsupported static MCP Registry format.".into(),
        ));
    }
    static_meta_cache().write().await.insert(
        key,
        CachedStaticMeta {
            fetched_at: Instant::now(),
            meta: meta.clone(),
        },
    );
    Ok(meta)
}

async fn load_search_index(
    client: &reqwest::Client,
    meta_url: &url::Url,
    meta: &StaticRegistryMeta,
) -> Result<Vec<SearchIndexEntry>> {
    let key = meta_url.as_str().to_owned();
    if let Some(cached) = static_index_cache().read().await.get(&key)
        && cached.fetched_at.elapsed() < STATIC_CACHE_TTL
    {
        return Ok(cached.entries.clone());
    }
    let index_url = resolve_static_asset(meta_url, &meta.search_index)?;
    let entries = client
        .get(index_url)
        .timeout(Duration::from_secs(15))
        .send()
        .await?
        .error_for_status()?
        .json::<Vec<SearchIndexEntry>>()
        .await?;
    static_index_cache().write().await.insert(
        key,
        CachedSearchIndex {
            fetched_at: Instant::now(),
            entries: entries.clone(),
        },
    );
    Ok(entries)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) async fn npm_listing(
    client: &reqwest::Client,
    registry_url: &str,
    name: &str,
) -> Result<CatalogServer> {
    if name.is_empty() || name.len() > 512 {
        return Err(OperonError::Validation(
            "Invalid MCP Registry server name.".into(),
        ));
    }
    let base = validate_registry_url(registry_url)?;
    if is_static_registry_url(&base) {
        let meta = load_static_meta(client, &base).await?;
        let rel = meta.latest_template.replace("{key}", &server_key(name));
        let url = resolve_static_asset(&base, &rel)?;
        let record = client
            .get(url)
            .timeout(Duration::from_secs(12))
            .send()
            .await?
            .error_for_status()?
            .json::<RegistryRecord>()
            .await?;
        if record.server.name != name {
            return Err(OperonError::Validation(
                "This MCP Registry listing does not match the requested server.".into(),
            ));
        }
        return active_listing(client, &base, record)
            .await?
            .filter(|entry| entry.name == name)
            .ok_or_else(|| {
                OperonError::Validation("This MCP Registry listing is no longer active.".into())
            });
    }

    let mut url = base.clone();
    url.path_segments_mut()
        .map_err(|_| OperonError::Validation("Enter a valid HTTPS MCP Registry URL.".into()))?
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
    active_listing(client, &base, record)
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
    registry_base: &url::Url,
    record: RegistryRecord,
) -> Result<Option<CatalogServer>> {
    match record.meta.official.status.as_str() {
        "active" => return Ok(Some(finalize_server(record))),
        "deprecated" if !is_static_registry_url(registry_base) => {}
        _ => return Ok(None),
    }
    let mut history_url = registry_base.clone();
    history_url
        .path_segments_mut()
        .map_err(|_| OperonError::Validation("Enter a valid HTTPS MCP Registry URL.".into()))?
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
            _ => return Ok(best.map(finalize_server)),
        }
    }
}

async fn browse_static(
    client: &reqwest::Client,
    meta_url: &url::Url,
    search: &str,
    cursor: Option<&str>,
) -> Result<CatalogPage> {
    let meta = load_static_meta(client, meta_url).await?;
    if search.is_empty() {
        let page_index: usize = match cursor {
            None | Some("") => 0,
            Some(raw) => raw.parse::<usize>().map_err(|_| {
                OperonError::Validation("Invalid registry pagination cursor.".into())
            })?,
        };
        let rel = meta.pages_template.replace("{page}", &page_index.to_string());
        let page_url = resolve_static_asset(meta_url, &rel)?;
        let page = client
            .get(page_url)
            .timeout(Duration::from_secs(12))
            .send()
            .await?
            .error_for_status()?
            .json::<RegistryPage>()
            .await?;
        let servers = page
            .servers
            .into_iter()
            .filter(|entry| entry.meta.official.status == "active")
            .map(finalize_server)
            .collect();
        return Ok(CatalogPage {
            servers,
            next_cursor: page.metadata.next_cursor.filter(|value| !value.is_empty()),
        });
    }

    let entries = load_search_index(client, meta_url, &meta).await?;
    let needle = search.to_lowercase();
    let offset: usize = match cursor {
        None | Some("") => 0,
        Some(raw) => raw.parse::<usize>().map_err(|_| {
            OperonError::Validation("Invalid registry pagination cursor.".into())
        })?,
    };
    let matches: Vec<&SearchIndexEntry> = entries
        .iter()
        .filter(|entry| {
            entry.n.to_lowercase().contains(&needle)
                || entry.t.to_lowercase().contains(&needle)
                || entry.d.to_lowercase().contains(&needle)
        })
        .collect();
    let page_size = usize::from(PAGE_SIZE);
    let end = offset.saturating_add(page_size).min(matches.len());
    let next_cursor = (end < matches.len()).then(|| end.to_string());
    let keys: Vec<String> = if offset < matches.len() {
        matches[offset..end].iter().map(|entry| entry.k.clone()).collect()
    } else {
        Vec::new()
    };
    let servers = stream::iter(keys)
        .map(|key| {
            let rel = meta.latest_template.replace("{key}", &key);
            let meta_url = meta_url.clone();
            async move {
                let url = resolve_static_asset(&meta_url, &rel)?;
                let record = client
                    .get(url)
                    .timeout(Duration::from_secs(12))
                    .send()
                    .await?
                    .error_for_status()?
                    .json::<RegistryRecord>()
                    .await?;
                Ok::<_, OperonError>(finalize_server(record))
            }
        })
        .buffered(8)
        .try_collect()
        .await?;
    Ok(CatalogPage {
        servers,
        next_cursor,
    })
}

/// Query one page of current listings from a dynamic MCP Registry v0.1 API or
/// an O-Hub static GitHub Pages index.
pub async fn browse(
    client: &reqwest::Client,
    registry_url: &str,
    search: &str,
    cursor: Option<&str>,
) -> Result<CatalogPage> {
    let base = validate_registry_url(registry_url)?;
    let search = search.trim();
    if search.len() > 512 || cursor.is_some_and(|value| value.len() > 4096) {
        return Err(OperonError::Validation(
            "Registry search or cursor is too long.".into(),
        ));
    }
    if is_static_registry_url(&base) {
        return browse_static(client, &base, search, cursor).await;
    }

    if !search.is_empty() && search.chars().count() < 3 {
        return Err(OperonError::Validation(
            "Enter at least three characters to search the MCP Registry.".into(),
        ));
    }
    let mut url = base.clone();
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
            .map(|entry| active_listing(client, &base, entry))
            .buffered(4)
            .try_filter_map(|entry| async { Ok(entry) })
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
        let base = url::Url::parse(OFFICIAL_REGISTRY_URL).unwrap();
        let mut servers = Vec::new();
        for record in page.servers {
            if let Some(server) = active_listing(&client, &base, record).await.unwrap() {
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

    #[test]
    fn validates_registry_urls_and_static_asset_paths() {
        assert!(validate_registry_url(DEFAULT_REGISTRY_URL).is_ok());
        assert!(validate_registry_url(OFFICIAL_REGISTRY_URL).is_ok());
        assert!(validate_registry_url("http://insecure.example/v0.1/servers").is_err());
        assert!(validate_registry_url("https://user:pass@example.com/v0.1/servers").is_err());
        assert!(validate_registry_url("https://example.com/v0.1/servers#frag").is_err());

        let meta_url = validate_registry_url(DEFAULT_REGISTRY_URL).unwrap();
        assert!(is_static_registry_url(&meta_url));
        assert!(!is_static_registry_url(
            &validate_registry_url(OFFICIAL_REGISTRY_URL).unwrap()
        ));
        assert_eq!(
            resolve_static_asset(&meta_url, "pages/0.json")
                .unwrap()
                .as_str(),
            "https://lukagray-dev.github.io/O-Hub/v0.1/pages/0.json"
        );
        assert!(resolve_static_asset(&meta_url, "../secret.json").is_err());
        assert!(resolve_static_asset(&meta_url, "https://evil.example/a.json").is_err());
        assert!(resolve_static_asset(&meta_url, "/etc/passwd").is_err());
    }

    #[test]
    fn labels_builtin_and_custom_registries_and_preserves_health() {
        assert_eq!(registry_source_label(DEFAULT_REGISTRY_URL), "O-Hub");
        assert_eq!(
            registry_source_label(OFFICIAL_REGISTRY_URL),
            "Official MCP Registry"
        );
        assert_eq!(
            registry_source_label("https://mcp.acme.dev/v0.1/servers"),
            "mcp.acme.dev"
        );
        assert_eq!(server_key("io.example/demo").len(), 64);
        assert_eq!(
            server_key("io.example/demo"),
            server_key("io.example/demo")
        );

        let record: RegistryRecord = serde_json::from_value(serde_json::json!({
            "server": { "name": "io.example/demo", "description": "Demo" },
            "_meta": {
                "io.modelcontextprotocol.registry/official": { "status": "active" },
                "io.o-hub/health": { "status": "auth_required" }
            }
        }))
        .unwrap();
        let server = finalize_server(record);
        assert_eq!(server.health.as_deref(), Some("auth_required"));
    }
}
