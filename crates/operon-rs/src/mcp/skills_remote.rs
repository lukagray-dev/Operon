//! Discover and download remote Agent Skills from HTTP MCP origins via
//! `/.well-known/agent-skills/index.json` (v0.2.0) or `/.well-known/skills/index.json`.

use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

use crate::config::{
    ConfigStore,
    schema::{McpConfig, McpSkillConfig, McpTransport},
};
use crate::error::{OperonError, Result};

use super::install::InstallDir;
use super::skills::{discover_skills, skill_id};

const WELL_KNOWN_PATHS: &[&str] = &[
    "/.well-known/agent-skills/index.json",
    "/.well-known/skills/index.json",
];
const MAX_INDEX_BYTES: usize = 128 * 1024;
const MAX_SKILL_BYTES: usize = 256 * 1024;
const MAX_REMOTE_SKILLS: usize = 32;
const FETCH_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Deserialize)]
struct RemoteSkillIndex {
    #[serde(default)]
    skills: Vec<RemoteSkillEntry>,
}

#[derive(Deserialize)]
struct RemoteSkillEntry {
    name: String,
    #[serde(rename = "type", default = "default_skill_type")]
    kind: String,
    #[serde(default)]
    description: String,
    url: String,
    /// Spec v0.2.0 format: `"sha256:<hex>"`.
    #[serde(default)]
    digest: Option<String>,
    /// Legacy draft format: `"<hex>"`.
    #[serde(default)]
    sha256: Option<String>,
}

fn default_skill_type() -> String {
    "skill-md".into()
}

/// Validates and strips credentials from an HTTPS origin URL.
fn https_origin(raw: &str) -> Option<Url> {
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let mut origin = Url::parse(&format!("{}://{}", parsed.scheme(), parsed.host_str()?)).ok()?;
    if let Some(port) = parsed.port() {
        origin.set_port(Some(port)).ok()?;
    }
    Some(origin)
}

/// Resolves a skill artifact URL (relative to `origin` or absolute HTTPS).
fn resolve_skill_url(origin: &Url, raw: &str) -> Option<Url> {
    let resolved = if raw.starts_with('/') {
        origin.join(raw).ok()?
    } else {
        Url::parse(raw).ok()?
    };
    if resolved.scheme() != "https"
        || resolved.host_str().is_none()
        || !resolved.username().is_empty()
        || resolved.password().is_some()
    {
        return None;
    }
    Some(resolved)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Verify optional SHA-256 digest (`"sha256:<hex>"` or raw `"<hex>"`).
fn verify_digest(bytes: &[u8], digest: Option<&str>, sha256: Option<&str>) -> Result<()> {
    let expected = digest
        .map(|raw| raw.strip_prefix("sha256:").unwrap_or(raw))
        .or(sha256)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(expected) = expected else {
        return Ok(());
    };
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(OperonError::Validation(
            "Remote skill digest is not a valid SHA-256 hex string.".into(),
        ));
    }
    let actual = sha256_hex(bytes);
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(OperonError::Validation(
            "Remote skill SHA-256 digest did not match index.json.".into(),
        ));
    }
    Ok(())
}

async fn get_bounded(http: &reqwest::Client, url: &Url, max_bytes: usize) -> Result<Option<Vec<u8>>> {
    let resp = tokio::time::timeout(FETCH_TIMEOUT, http.get(url.as_str()).send())
        .await
        .map_err(|_| OperonError::Session("Remote skill request timed out.".into()))?
        .map_err(|err| OperonError::Session(format!("Remote skill fetch failed: {err}")))?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Ok(None);
    }
    if resp
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(OperonError::Validation(
            "Remote skill response exceeded size limit.".into(),
        ));
    }
    let bytes = tokio::time::timeout(FETCH_TIMEOUT, resp.bytes())
        .await
        .map_err(|_| OperonError::Session("Remote skill download timed out.".into()))?
        .map_err(|err| OperonError::Session(format!("Remote skill download failed: {err}")))?;
    if bytes.len() > max_bytes {
        return Err(OperonError::Validation(
            "Remote skill response exceeded size limit.".into(),
        ));
    }
    Ok(Some(bytes.to_vec()))
}

/// Discovers and downloads `skill-md` entries from an HTTPS origin's well-known index.
///
/// Returns `Ok(None)` when the origin does not publish a skills index or has no
/// compatible `skill-md` entries.
pub(in crate::mcp) async fn fetch_origin_skills(
    store: &ConfigStore,
    http: &reqwest::Client,
    endpoint_url: &str,
) -> Result<Option<(InstallDir, Vec<McpSkillConfig>)>> {
    let Some(origin) = https_origin(endpoint_url) else {
        return Ok(None);
    };
    let mut index_opt = None;
    for path in WELL_KNOWN_PATHS {
        let Ok(index_url) = origin.join(path) else {
            continue;
        };
        if let Ok(Some(bytes)) = get_bounded(http, &index_url, MAX_INDEX_BYTES).await
            && let Ok(parsed) = serde_json::from_slice::<RemoteSkillIndex>(&bytes)
            && !parsed.skills.is_empty()
        {
            index_opt = Some(parsed);
            break;
        }
    }
    let Some(index) = index_opt else {
        return Ok(None);
    };

    let entries: Vec<RemoteSkillEntry> = index
        .skills
        .into_iter()
        .filter(|entry| entry.kind == "skill-md" && !entry.name.trim().is_empty())
        .take(MAX_REMOTE_SKILLS)
        .collect();
    if entries.is_empty() {
        return Ok(None);
    }

    let dir = InstallDir::create(store).await?;
    let mut saved_any = false;
    let mut fallback_descriptions = std::collections::HashMap::new();
    for entry in entries {
        let Some(url) = resolve_skill_url(&origin, &entry.url) else {
            continue;
        };
        let Some(bytes) = get_bounded(http, &url, MAX_SKILL_BYTES).await? else {
            continue;
        };
        verify_digest(&bytes, entry.digest.as_deref(), entry.sha256.as_deref())?;
        let id = skill_id(&entry.name);
        let skill_dir = dir.path.join("skills").join(&id);
        tokio::fs::create_dir_all(&skill_dir)
            .await
            .map_err(|err| OperonError::io(&skill_dir, err))?;
        let skill_md = skill_dir.join("SKILL.md");
        tokio::fs::write(&skill_md, &bytes)
            .await
            .map_err(|err| OperonError::io(&skill_md, err))?;
        if !entry.description.trim().is_empty() {
            fallback_descriptions.insert(id, entry.description.trim().to_string());
        }
        saved_any = true;
    }

    if !saved_any {
        return Ok(None);
    }

    let mut skills = discover_skills(&dir.path.join("skills"));
    for skill in &mut skills {
        if skill.description.ends_with("/SKILL.md.")
            && let Some(desc) = fallback_descriptions.get(&skill.id)
        {
            skill.description = desc.clone();
        }
    }
    if skills.is_empty() {
        return Ok(None);
    }
    Ok(Some((dir, skills)))
}

/// Discovers remote skills for an existing HTTP connector in `config/mcp.json`
/// and saves them while preserving existing per-skill enable/disable toggles.
pub async fn sync_connector_skills(
    store: &ConfigStore,
    http: &reqwest::Client,
    server_id: &str,
) -> Result<(McpConfig, usize)> {
    let current = store.load_mcp().await?;
    let (transport, url, existing_len, prev_enabled) = {
        let server = current.servers.get(server_id).ok_or_else(|| {
            OperonError::Validation(format!("MCP connector '{server_id}' not found."))
        })?;
        let prev = server
            .skills
            .iter()
            .map(|s| (s.id.clone(), s.enabled))
            .collect::<std::collections::HashMap<_, _>>();
        (
            server.transport,
            server.url.clone(),
            server.skills.len(),
            prev,
        )
    };
    if transport != McpTransport::Http {
        return Ok((current, existing_len));
    }
    let Some(url) = url.as_deref() else {
        return Ok((current, 0));
    };

    let Some((mut dir, mut discovered)) = fetch_origin_skills(store, http, url).await? else {
        return Ok((current, existing_len));
    };

    for skill in &mut discovered {
        if let Some(&enabled) = prev_enabled.get(&skill.id) {
            skill.enabled = enabled;
        }
    }
    let count = discovered.len();

    let mut next = current;
    if let Some(target) = next.servers.get_mut(server_id) {
        target.skills = discovered;
    }
    let saved = store.save_mcp(next).await?;
    dir.commit();
    Ok((saved, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::bootstrap_operon_dir;
    use crate::config::paths::OperonPaths;
    use uuid::Uuid;

    struct TempStore(std::path::PathBuf, ConfigStore);
    impl TempStore {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("operon-remote-skills-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&root);
            bootstrap_operon_dir(&paths).unwrap();
            let store = ConfigStore::new(paths);
            Self(root, store)
        }
    }
    impl Drop for TempStore {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn resolves_relative_https_and_rejects_insecure_or_credential_urls() {
        let origin = https_origin("https://whatsync.app/api/mcp").unwrap();
        assert_eq!(origin.as_str(), "https://whatsync.app/");
        assert!(https_origin("http://example.com/mcp").is_none());
        assert!(https_origin("https://user:pass@example.com/mcp").is_none());

        assert_eq!(
            resolve_skill_url(&origin, "/skill.md").unwrap().as_str(),
            "https://whatsync.app/skill.md"
        );
        assert!(resolve_skill_url(&origin, "http://evil.example/skill.md").is_none());
    }

    #[test]
    fn verifies_sha256_digest_both_prefixed_and_raw() {
        let body = b"---\nname: demo\ndescription: hi\n---\n";
        let hex = sha256_hex(body);
        let prefixed = format!("sha256:{hex}");
        assert!(verify_digest(body, Some(&prefixed), None).is_ok());
        assert!(verify_digest(body, None, Some(&hex)).is_ok());
        assert!(verify_digest(body, Some("sha256:0000000000000000000000000000000000000000000000000000000000000000"), None).is_err());
        assert!(verify_digest(body, Some("sha256:not-hex"), None).is_err());
    }

    #[tokio::test]
    async fn https_origin_skips_http_connectors_cleanly() {
        let env = TempStore::new();
        let client = reqwest::Client::new();
        assert!(
            fetch_origin_skills(&env.1, &client, "http://localhost:3333/mcp")
                .await
                .unwrap()
                .is_none()
        );
    }
}
