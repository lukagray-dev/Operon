//! Read desktop MCP bundles into a private profile directory.

use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::Value;
use zip::ZipArchive;

use crate::{
    config::{
        ConfigStore,
        schema::{McpPresentation, McpServerConfig, McpTransport},
    },
    error::{OperonError, Result},
    mcp::marketplace::remote_endpoint,
};

use super::{InstallDir, InstalledConnector, add_connectors, connector_id, invalid, stdio};

const MAX_ARCHIVE: usize = 32 * 1024 * 1024;
const MAX_MANIFEST: u64 = 512 * 1024;
const MAX_EXPANDED: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 25_000;

#[derive(Deserialize)]
struct Manifest {
    manifest_version: String,
    name: String,
    display_name: Option<String>,
    description: Option<String>,
    version: Option<String>,
    homepage: Option<String>,
    icon: Option<String>,
    server: Server,
    #[serde(default)]
    user_config: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Server {
    #[serde(rename = "type")]
    kind: String,
    mcp_config: LaunchSettings,
}

#[derive(Clone, Default, Deserialize)]
struct LaunchSettings {
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<BTreeMap<String, String>>,
    #[serde(default)]
    platform_overrides: BTreeMap<String, LaunchSettings>,
}

enum Prepared {
    Bundle(InstallDir, String, Box<McpServerConfig>),
    Plugin {
        dir: InstallDir,
        has_skills: bool,
        servers: Vec<(String, McpServerConfig)>,
    },
}

pub async fn import_archive(store: &ConfigStore, encoded: String) -> Result<InstalledConnector> {
    if encoded.len() > MAX_ARCHIVE.div_ceil(3) * 4 {
        return Err(invalid("Choose an MCP archive of 32 MiB or less."));
    }
    let dir = InstallDir::create(store).await?;
    let prepared = tokio::task::spawn_blocking(move || {
        let data = STANDARD
            .decode(encoded)
            .map_err(|_| invalid("The archive upload is invalid."))?;
        if data.len() > MAX_ARCHIVE {
            return Err(invalid("Choose an MCP archive of 32 MiB or less."));
        }
        let zip = ZipArchive::new(Cursor::new(data))
            .map_err(|_| invalid("The file is not a readable ZIP archive."))?;
        if zip.len() > MAX_FILES {
            return Err(invalid("The archive contains too many entries."));
        }
        if zip.file_names().any(|name| name == "manifest.json") {
            let (name, connector) = unpack(zip, &dir.path)?;
            Ok(Prepared::Bundle(dir, name, Box::new(connector)))
        } else {
            let (has_skills, servers) = plugin_connectors(zip, &dir.path)?;
            Ok(Prepared::Plugin {
                dir,
                has_skills,
                servers,
            })
        }
    })
    .await
    .map_err(|err| OperonError::Session(format!("MCP archive import failed: {err}")))??;
    match prepared {
        Prepared::Bundle(dir, name, connector) => dir.save(store, &name, *connector).await,
        Prepared::Plugin {
            dir,
            has_skills,
            servers,
        } => {
            if has_skills {
                dir.save_many(store, servers).await
            } else {
                add_connectors(store, servers).await
            }
        }
    }
}

fn read_json(zip: &mut ZipArchive<Cursor<Vec<u8>>>, path: &str) -> Result<Option<Value>> {
    let file = match zip.by_name(path) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(_) => return Err(invalid("The archive contains unreadable metadata.")),
    };
    if file.is_symlink() || !file.is_file() {
        return Err(invalid("The archive metadata must be a regular file."));
    }
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| OperonError::io(path, err))?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err(invalid("The archive metadata is too large."));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|err| OperonError::json(path, err))
}

/// Portable plugin archives import compatible remote MCP metadata and safely
/// extract only `skills/` entries so skills stay isolated from other plugin code.
fn plugin_connectors(
    mut zip: ZipArchive<Cursor<Vec<u8>>>,
    install_root: &Path,
) -> Result<(bool, Vec<(String, McpServerConfig)>)> {
    let manifest = match read_json(&mut zip, "plugin.json")? {
        Some(value) => Some(value),
        None => match read_json(&mut zip, ".codex-plugin/plugin.json")? {
            Some(value) => Some(value),
            None => read_json(&mut zip, ".claude-plugin/plugin.json")?,
        },
    }
    .ok_or_else(|| {
        invalid("Choose an MCP Bundle or a plugin ZIP with its manifest at the archive root.")
    })?;
    let name = manifest["name"]
        .as_str()
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| invalid("The plugin manifest is missing its name."))?;
    let icon = super::super::icons::plugin_icon(&manifest).and_then(|raw| {
        super::super::icons::declared_icon(raw).or_else(|| {
            let path = raw.strip_prefix("./").unwrap_or(raw);
            portable_path(path)?;
            let file = zip.by_name(path).ok()?;
            if !file.is_file() || file.is_symlink() {
                return None;
            }
            embedded_icon(file)
        })
    });
    let config = match manifest.get("mcpServers") {
        Some(Value::Object(_)) => Some(manifest.clone()),
        Some(Value::String(path)) => {
            let path = path.strip_prefix("./").unwrap_or(path);
            portable_path(path)
                .ok_or_else(|| invalid("Plugin MCP configuration must stay inside the archive."))?;
            read_json(&mut zip, path)?
        }
        _ => match read_json(&mut zip, "mcp.json")? {
            Some(config) => Some(config),
            None => read_json(&mut zip, ".mcp.json")?,
        },
    };
    let skills = extract_plugin_skills(&mut zip, install_root)?;
    let has_skills = !skills.is_empty();
    let mut connectors = Vec::new();
    if let Some(servers) = config
        .as_ref()
        .and_then(|config| config["mcpServers"].as_object())
    {
        if servers.len() > 64 {
            return Err(invalid(
                "The archive contains more than 64 MCP connector definitions.",
            ));
        }
        for (id, server) in servers {
            if let Some(remote) = remote_endpoint(server) {
                connectors.push((
                    connector_id(&format!("{name}_{id}")),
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
                        presentation: Some(McpPresentation {
                            title: Some(if servers.len() == 1 {
                                manifest["interface"]["displayName"]
                                    .as_str()
                                    .unwrap_or(name)
                                    .into()
                            } else {
                                format!("{name} · {id}")
                            }),
                            description: manifest["description"].as_str().map(str::to_owned),
                            source: Some("Plugin archive".into()),
                            version: manifest["version"].as_str().map(str::to_owned),
                            website: manifest["homepage"].as_str().map(str::to_owned),
                            icon: icon.clone(),
                            ..Default::default()
                        }),
                        skills: skills.clone(),
                    },
                ));
            }
        }
    }
    if connectors.is_empty() && has_skills {
        connectors.push((
            connector_id(name),
            McpServerConfig {
                enabled: true,
                transport: McpTransport::Skills,
                command: None,
                args: None,
                env: None,
                url: None,
                headers: None,
                inbound: None,
                presentation: Some(McpPresentation {
                    title: Some(
                        manifest["interface"]["displayName"]
                            .as_str()
                            .unwrap_or(name)
                            .into(),
                    ),
                    description: manifest["description"].as_str().map(str::to_owned),
                    source: Some("Plugin archive".into()),
                    version: manifest["version"].as_str().map(str::to_owned),
                    website: manifest["homepage"].as_str().map(str::to_owned),
                    icon,
                    ..Default::default()
                }),
                skills,
            },
        ));
    }
    Ok((has_skills, connectors))
}

fn extract_plugin_skills(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    root: &Path,
) -> Result<Vec<crate::config::schema::McpSkillConfig>> {
    let mut seen = HashSet::new();
    let mut remaining = MAX_EXPANDED;
    let mut extracted_any = false;
    for index in 0..zip.len() {
        let file = zip
            .by_index(index)
            .map_err(|_| invalid("The archive contains an unreadable entry."))?;
        let name = file.name().strip_suffix('/').unwrap_or(file.name());
        if name != "skills" && !name.starts_with("skills/") {
            continue;
        }
        let relative = portable_path(name)
            .ok_or_else(|| invalid("The archive contains an unsafe file path."))?;
        let mode = file.unix_mode().unwrap_or(0);
        let kind = mode & 0o170000;
        if !seen.insert(name.to_lowercase())
            || !matches!(kind, 0 | 0o100000 | 0o040000)
            || (kind == 0o040000 && !file.is_dir())
            || (kind == 0o100000 && file.is_dir())
        {
            return Err(invalid(
                "The archive contains duplicate paths or unsupported file types.",
            ));
        }
        let target = root.join(relative);
        if file.is_dir() {
            fs::create_dir_all(&target).map_err(|err| OperonError::io(&target, err))?;
            continue;
        }
        if file.size() > remaining {
            return Err(invalid("The expanded plugin skills exceed 256 MiB."));
        }
        let parent = target
            .parent()
            .expect("archive paths stay below their root");
        fs::create_dir_all(parent).map_err(|err| OperonError::io(parent, err))?;
        let mut output = File::create_new(&target).map_err(|err| OperonError::io(&target, err))?;
        let written = io::copy(&mut file.take(remaining + 1), &mut output)
            .map_err(|err| OperonError::io(&target, err))?;
        remaining = remaining
            .checked_sub(written)
            .ok_or_else(|| invalid("The expanded plugin skills exceed 256 MiB."))?;
        extracted_any = true;
    }
    if !extracted_any {
        return Ok(Vec::new());
    }
    Ok(super::super::skills::discover_skills(&root.join("skills")))
}

/// A single path policy works on all hosts, including DOS device names and
/// streams on Windows. Backslashes and ambiguous components are rejected.
fn portable_path(raw: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in raw.split('/') {
        let base = part
            .split('.')
            .next()?
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let reserved = matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"))
            .is_some_and(|suffix| {
                matches!(
                    suffix,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        if part.is_empty()
            || part.ends_with([' ', '.'])
            || part.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
            || part.chars().any(char::is_control)
            || reserved
        {
            return None;
        }
        path.push(part);
    }
    Some(path)
}

fn bundle_manifest(zip: &mut ZipArchive<Cursor<Vec<u8>>>) -> Result<Manifest> {
    let manifest = read_json(zip, "manifest.json")?.ok_or_else(|| {
        invalid("This archive must contain an MCP Bundle manifest.json at its root.")
    })?;
    let manifest: Manifest =
        serde_json::from_value(manifest).map_err(|err| OperonError::json("manifest.json", err))?;
    if !matches!(manifest.manifest_version.as_str(), "0.1" | "0.2" | "0.3")
        || manifest.name.trim().is_empty()
    {
        return Err(invalid(
            "Unsupported MCP bundle manifest version or missing bundle name.",
        ));
    }
    Ok(manifest)
}

fn unpack(mut zip: ZipArchive<Cursor<Vec<u8>>>, root: &Path) -> Result<(String, McpServerConfig)> {
    let manifest = bundle_manifest(&mut zip)?;
    let mut seen = HashSet::new();
    let mut remaining = MAX_EXPANDED;
    for index in 0..zip.len() {
        let file = zip
            .by_index(index)
            .map_err(|_| invalid("The archive contains an unreadable entry."))?;
        let name = file.name().strip_suffix('/').unwrap_or(file.name());
        let relative = portable_path(name)
            .ok_or_else(|| invalid("The archive contains an unsafe file path."))?;
        let mode = file.unix_mode().unwrap_or(0);
        let kind = mode & 0o170000;
        if !seen.insert(name.to_lowercase())
            || !matches!(kind, 0 | 0o100000 | 0o040000)
            || (kind == 0o040000 && !file.is_dir())
            || (kind == 0o100000 && file.is_dir())
        {
            return Err(invalid(
                "The archive contains duplicate paths or unsupported file types.",
            ));
        }
        let target = root.join(relative);
        if file.is_dir() {
            fs::create_dir_all(&target).map_err(|err| OperonError::io(&target, err))?;
            continue;
        }
        if file.size() > remaining {
            return Err(invalid("The expanded MCP bundle exceeds 256 MiB."));
        }
        let parent = target
            .parent()
            .expect("archive paths stay below their root");
        fs::create_dir_all(parent).map_err(|err| OperonError::io(parent, err))?;
        let mut output = File::create_new(&target).map_err(|err| OperonError::io(&target, err))?;
        // Enforce the limit on real output as well as the ZIP header lengths.
        let written = io::copy(&mut file.take(remaining + 1), &mut output)
            .map_err(|err| OperonError::io(&target, err))?;
        remaining = remaining
            .checked_sub(written)
            .ok_or_else(|| invalid("The expanded MCP bundle exceeds 256 MiB."))?;
        #[cfg(unix)]
        if mode & 0o111 != 0 {
            use std::os::unix::fs::PermissionsExt;
            output
                .set_permissions(fs::Permissions::from_mode(0o700))
                .map_err(|err| OperonError::io(&target, err))?;
        }
    }
    let mut connector = bundle_connector(&manifest, root)?;
    connector.skills = super::super::skills::discover_skills(&root.join("skills"));
    let icon = manifest.icon.as_deref().and_then(|raw| {
        let path = portable_path(raw.strip_prefix("./").unwrap_or(raw))?;
        embedded_icon(File::open(root.join(path)).ok()?)
    });
    connector.presentation = Some(McpPresentation {
        title: manifest
            .display_name
            .or_else(|| Some(manifest.name.clone())),
        description: manifest.description,
        source: Some("MCP Bundle".into()),
        version: manifest.version,
        website: manifest.homepage,
        icon,
        ..Default::default()
    });
    Ok((manifest.name, connector))
}

fn embedded_icon(reader: impl Read) -> Option<String> {
    let mut data = Vec::new();
    reader
        .take(super::super::icons::MAX_ICON_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    super::super::icons::image_data(&data)
}

fn bundle_connector(manifest: &Manifest, root: &Path) -> Result<McpServerConfig> {
    let mut settings = manifest.server.mcp_config.clone();
    let platform = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    };
    if let Some(override_) = settings.platform_overrides.remove(platform) {
        settings.command = override_.command.or(settings.command);
        settings.args = override_.args.or(settings.args);
        if let Some(env) = override_.env {
            settings.env.get_or_insert_with(BTreeMap::new).extend(env);
        }
    }
    let expand = |value: &str| expand_value(value, root, &manifest.user_config);
    let command = settings
        .command
        .as_deref()
        .ok_or_else(|| invalid("The MCP bundle is missing its launch command."))?;
    let launch = match (manifest.server.kind.as_str(), command) {
        ("node", "node") | ("python", "python" | "python3" | "uv") => command.to_owned(),
        ("binary", _) => {
            let relative = command.strip_prefix("${__dirname}/").unwrap_or(command);
            let mut path =
                root.join(portable_path(relative).ok_or_else(|| {
                    invalid("The MCP bundle executable must be inside the bundle.")
                })?);
            if cfg!(windows) && path.extension().is_none() {
                path.set_extension("exe");
            }
            if !path.is_file() {
                return Err(invalid(
                    "The MCP bundle has no executable for this platform.",
                ));
            }
            path.to_string_lossy().into_owned()
        }
        _ => {
            return Err(invalid(
                "This MCP bundle uses an unsupported runtime or command.",
            ));
        }
    };
    let args = settings
        .args
        .unwrap_or_default()
        .into_iter()
        .map(|value| expand(&value))
        .collect::<Result<Vec<_>>>()?;
    let env = settings
        .env
        .unwrap_or_default()
        .into_iter()
        .map(|(key, value)| {
            if key.is_empty() || key.contains(['=', '\0']) {
                return Err(invalid(
                    "The MCP bundle has an invalid environment variable name.",
                ));
            }
            Ok((key, expand(&value)?))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    Ok(stdio(launch, args, env))
}

fn expand_value(raw: &str, root: &Path, user_config: &BTreeMap<String, Value>) -> Result<String> {
    let mut expanded = String::new();
    let mut tail = raw;
    while let Some((literal, variable)) = tail.split_once("${") {
        expanded.push_str(literal);
        let (name, remaining) = variable
            .split_once('}')
            .ok_or_else(|| invalid("Invalid MCP bundle placeholder."))?;
        tail = remaining;
        let value = match name {
            "__dirname" => Some(root.to_owned()),
            "pathSeparator" | "/" => Some(PathBuf::from(std::path::MAIN_SEPARATOR_STR)),
            "HOME" => dirs::home_dir(),
            "DESKTOP" => dirs::desktop_dir(),
            "DOCUMENTS" => dirs::document_dir(),
            "DOWNLOADS" => dirs::download_dir(),
            key if key.starts_with("user_config.") => {
                let field = user_config.get(&key["user_config.".len()..])
                    .ok_or_else(|| invalid("The MCP bundle references an unknown configuration field."))?;
                match field.get("default") {
                    Some(Value::String(value)) if field["sensitive"] != true => {
                        expanded.push_str(&expand_value(value, root, &BTreeMap::new())?);
                    }
                    Some(Value::Bool(_) | Value::Number(_)) if field["sensitive"] != true => {
                        expanded.push_str(&field["default"].to_string());
                    }
                    _ => return Err(invalid("This bundle needs user configuration before import. Configure its command manually.")),
                }
                continue;
            }
            _ => return Err(invalid("The MCP bundle contains an unsupported launch placeholder.")),
        }.ok_or_else(|| invalid("The MCP bundle references a folder unavailable on this host."))?;
        expanded.push_str(&value.to_string_lossy());
    }
    expanded.push_str(tail);
    if expanded.contains('\0') {
        return Err(invalid("The MCP bundle contains an invalid launch value."));
    }
    Ok(expanded)
}
