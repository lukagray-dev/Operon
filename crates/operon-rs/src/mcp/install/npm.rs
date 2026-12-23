//! Install a versioned public Registry npm package into the Operon profile.

use std::{collections::BTreeMap, path::Path, process::Stdio, time::Duration};

use serde_json::Value;
use tokio::process::Command;

use crate::{
    config::ConfigStore,
    error::{OperonError, Result},
    mcp::catalog::{self, CatalogPackage},
};

use super::{InstallDir, InstalledConnector, invalid, stdio};

struct Launch {
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

fn npm_name(name: &str) -> bool {
    fn part(part: &str) -> bool {
        part.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || part.as_bytes().first().is_some_and(u8::is_ascii_digit)
    }
    let valid = |segment: &str| {
        part(segment)
            && segment.bytes().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'_')
            })
    };
    name.len() <= 214
        && if let Some(scoped) = name.strip_prefix('@') {
            scoped
                .split_once('/')
                .is_some_and(|(scope, package)| valid(scope) && valid(package))
        } else {
            valid(name)
        }
}

fn literal(value: &Value) -> Option<&str> {
    value.as_str().filter(|v| !v.contains(['{', '}', '\0']))
}

/// Registry metadata describes two different argument lists. npm flags are
/// deliberately unsupported here. Program flags go to the package, after its entry point.
fn launch(package: &CatalogPackage) -> Option<Launch> {
    if package.registry_type != "npm"
        || !npm_name(&package.identifier)
        || semver::Version::parse(package.version.as_deref()?).is_err()
        || package.registry_base_url.as_deref().is_some_and(|url| {
            !matches!(
                url,
                "https://registry.npmjs.org" | "https://registry.npmjs.org/"
            )
        })
        || package.transport["type"] != "stdio"
        || !matches!(package.runtime_hint.as_deref(), None | Some("npx" | "node"))
        || !package.runtime_arguments.is_empty()
    {
        return None;
    }
    let mut args = Vec::new();
    for argument in &package.package_arguments {
        match argument["type"].as_str()? {
            "named" => args.push(literal(&argument["name"])?.into()),
            "positional" => {
                args.push(
                    literal(argument.get("value").or_else(|| argument.get("default"))?)?.into(),
                );
                continue;
            }
            _ => return None,
        }
        if let Some(value) = argument.get("value").or_else(|| argument.get("default")) {
            args.push(literal(value)?.into());
        } else if argument["isRequired"] == true {
            // A required named argument without a value needs a configuration form.
            return None;
        }
    }
    let mut env = BTreeMap::new();
    for variable in &package.environment_variables {
        let name = literal(&variable["name"])?;
        if name.is_empty() || name.contains('=') {
            return None;
        }
        let value = if variable["isSecret"] == true {
            ""
        } else if let Some(value) = variable.get("value").or_else(|| variable.get("default")) {
            literal(value)?
        } else {
            ""
        };
        env.insert(name.into(), value.into());
    }
    Some(Launch { args, env })
}

pub(in crate::mcp) fn is_compatible_npm(package: &CatalogPackage) -> bool {
    launch(package).is_some()
}

pub async fn install_npm(
    store: &ConfigStore,
    client: &reqwest::Client,
    registry_url: &str,
    name: &str,
    identifier: &str,
    version: &str,
) -> Result<InstalledConnector> {
    let listing = tokio::time::timeout(
        Duration::from_secs(23),
        catalog::npm_listing(client, registry_url, name),
    )
    .await
    .map_err(|_| invalid("The MCP Registry took too long to confirm this package."))??;
    let package = listing.packages.iter().find(|entry| {
        entry.identifier == identifier && entry.version.as_deref() == Some(version)
            && is_compatible_npm(entry)
    }).ok_or_else(|| invalid("The selected npm package changed or requires manual setup. Refresh Browse and try again."))?;
    let launch = launch(package).expect("validated package");
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let dir = InstallDir::create(store).await?;
    // A private package root keeps npm from walking up the directory tree
    // and installing into an unrelated project under the user's home.
    let manifest = dir.path.join("package.json");
    tokio::fs::write(&manifest, br#"{"private":true}"#)
        .await
        .map_err(|err| OperonError::io(&manifest, err))?;
    let selector = format!("{identifier}@{version}");

    // Use only a validated package spec after the option separator. Lifecycle
    // scripts and generated launch shims are unnecessary for the Node entry point.
    let mut command = Command::new(npm);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
        .current_dir(&dir.path)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "install",
            "--global=false",
            "--ignore-scripts",
            "--no-bin-links",
            "--no-audit",
            "--no-fund",
            "--omit=dev",
            "--registry=https://registry.npmjs.org/",
        ]);
    if let Some((scope, _)) = identifier.split_once('/') {
        command.arg(format!("--{scope}:registry=https://registry.npmjs.org/"));
    }
    command.args(["--", &selector]);
    let status = tokio::time::timeout(Duration::from_secs(90), command.status()).await
        .map_err(|_| invalid("npm installation timed out."))?
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                invalid("Install Node.js and npm on the Operon host, then restart Operon and try again.")
            } else { OperonError::io(npm, err) }
        })?;
    if !status.success() {
        return Err(invalid(
            "npm could not install this package with lifecycle scripts disabled.",
        ));
    }
    let package_dir = dir.path.join("node_modules").join(identifier);
    let bin = entry_point(&package_dir).await?;
    let mut args = vec![bin];
    args.extend(launch.args);
    let mut connector = stdio("node".into(), args, launch.env);
    connector.skills = super::super::skills::discover_skills(&package_dir.join("skills"));
    connector.presentation = Some(crate::config::schema::McpPresentation {
        title: listing.title,
        description: Some(listing.description),
        source: Some(catalog::registry_source_label(registry_url)),
        version: Some(version.into()),
        website: listing.website,
        repository: listing.repository.map(|entry| entry.url),
        icon: listing.icon,
    });
    dir.save(store, name, connector).await
}

async fn entry_point(package_dir: &Path) -> Result<String> {
    let package_json = package_dir.join("package.json");
    let bytes = tokio::fs::read(&package_json)
        .await
        .map_err(|err| OperonError::io(&package_json, err))?;
    let metadata: Value = serde_json::from_slice(&bytes)
        .map_err(|err| OperonError::json(package_json.display().to_string(), err))?;
    let bin = &metadata["bin"];
    let bin = bin
        .as_str()
        .or_else(|| {
            let map = bin.as_object()?;
            let short_name = metadata["name"].as_str()?.rsplit('/').next()?;
            map.get(short_name)
                .or_else(|| (map.len() == 1).then(|| map.values().next()).flatten())?
                .as_str()
        })
        .ok_or_else(|| invalid("This package does not declare a single MCP executable."))?;
    let root = tokio::fs::canonicalize(package_dir)
        .await
        .map_err(|err| OperonError::io(package_dir, err))?;
    let path = tokio::fs::canonicalize(root.join(bin))
        .await
        .map_err(|err| OperonError::io(root.join(bin), err))?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(invalid(
            "The npm executable must be a file inside the installed package.",
        ));
    }
    Ok(crate::policy::strip_windows_verbatim_prefix(path)
        .to_string_lossy()
        .into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn registry_launch_uses_literal_arguments_and_leaves_secrets_blank() {
        let package: CatalogPackage = serde_json::from_value(json!({
            "registryType": "npm",
            "identifier": "@example/search",
            "version": "1.2.3-beta.1",
            "transport": { "type": "stdio" },
            "packageArguments": [
                { "type": "named", "name": "--mode", "value": "local" },
                { "type": "positional", "value": "a path with spaces" }
            ],
            "environmentVariables": [
                { "name": "API_KEY", "isSecret": true, "value": "must not persist" },
                { "name": "REGION", "default": "us" }
            ]
        }))
        .unwrap();
        let launch = launch(&package).unwrap();
        assert_eq!(launch.args, ["--mode", "local", "a path with spaces"]);
        assert_eq!(launch.env["API_KEY"], "");
        assert_eq!(launch.env["REGION"], "us");
    }

    #[test]
    fn rejects_unpinned_urls_and_package_managers_with_runtime_flags() {
        let mut package = CatalogPackage {
            identifier: "@example/tool".into(),
            version: Some("1.0.0".into()),
            registry_type: "npm".into(),
            transport: json!({ "type": "stdio" }),
            ..Default::default()
        };
        assert!(is_compatible_npm(&package));
        for identifier in [
            "--global",
            "example;whoami",
            "https://example.com/file",
            "@example/../other",
            "example%PATH%",
        ] {
            package.identifier = identifier.into();
            assert!(!is_compatible_npm(&package), "{identifier}");
        }
        package.identifier = "example".into();
        package.version = Some("latest".into());
        assert!(!is_compatible_npm(&package));
        package.version = Some("1.0.0".into());
        package.registry_base_url = Some("https://unreviewed.example/".into());
        assert!(!is_compatible_npm(&package));
        package.registry_base_url = None;
        package.runtime_arguments = vec![json!({"type":"named", "name":"--package"})];
        assert!(!is_compatible_npm(&package));
    }
}
