//! Exercise connector installation through the profile and its permissions store.

use std::{
    fs,
    io::{Cursor, Write},
    path::PathBuf,
};

use serde_json::{Value, json};
use zip::{ZipWriter, write::SimpleFileOptions};

use super::*;
use crate::config::{OperonPaths, bootstrap_operon_dir, schema::PermissionGroupMode};

struct Profile(PathBuf);

impl Profile {
    fn new() -> (Self, ConfigStore) {
        let profile =
            Self(std::env::temp_dir().join(format!("operon-install-{}", uuid::Uuid::new_v4())));
        let paths = OperonPaths::from_root(&profile.0);
        bootstrap_operon_dir(&paths).unwrap();
        let store = ConfigStore::new(paths);
        (profile, store)
    }

    fn installed_count(&self) -> usize {
        fs::read_dir(self.0.join("mcp/installed")).unwrap().count()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn manifest() -> Value {
    json!({
        "manifest_version": "0.3",
        "name": "Example Search",
        "user_config": {"mode": {"type": "string", "default": "read"}},
        "server": {"type": "node", "mcp_config": {
            "command": "node",
            "args": ["${__dirname}/server/main.js", "${user_config.mode}"],
            "env": {"BASE": "1"},
            "platform_overrides": {"win32": {"env": {"WINDOWS": "1"}}}
        }}
    })
}

fn archive(extras: &[(&str, &str)], symlink: bool) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("manifest.json", options).unwrap();
    zip.write_all(&serde_json::to_vec(&manifest()).unwrap())
        .unwrap();
    zip.start_file("server/main.js", options).unwrap();
    // A real subprocess would create a marker. The import must only unpack the script.
    zip.write_all(b"require('fs').writeFileSync(__dirname + '/process-started', '')")
        .unwrap();
    for (path, body) in extras {
        zip.start_file(*path, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    if symlink {
        zip.add_symlink("server/linked", "../../outside", options)
            .unwrap();
    }
    STANDARD.encode(zip.finish().unwrap().into_inner())
}

#[tokio::test]
async fn imports_disabled_bundle_and_keeps_concurrent_installs_and_existing_settings() {
    let (profile, store) = Profile::new();
    let mut initial = store.load_mcp().await.unwrap();
    initial.servers.insert(
        "example_search".into(),
        stdio("custom".into(), vec![], BTreeMap::new()),
    );
    store.save_mcp(initial).await.unwrap();
    let (a, b) = tokio::join!(
        import_archive(&store, archive(&[], false)),
        import_archive(&store, archive(&[], false)),
    );
    let ids = [a.unwrap().id, b.unwrap().id];
    assert_ne!(ids[0], ids[1]);
    let config = store.load_mcp().await.unwrap();
    assert_eq!(config.servers.len(), 3);
    assert_eq!(
        config.servers["example_search"].command.as_deref(),
        Some("custom")
    );
    assert_eq!(profile.installed_count(), 2);
    let permissions = store.load_permissions().await.unwrap();
    for id in ids {
        let server = &config.servers[&id];
        assert!(!server.enabled);
        assert_eq!(server.command.as_deref(), Some("node"));
        let args = server.args.as_ref().unwrap();
        let script = PathBuf::from(&args[0]);
        assert!(script.is_file());
        assert!(!script.with_file_name("process-started").exists());
        assert_eq!(args[1], "read");
        let env = server.env.as_ref().unwrap();
        assert_eq!(env["BASE"], "1");
        assert_eq!(env.contains_key("WINDOWS"), cfg!(windows));
        assert_eq!(
            permissions.mcp_tools.servers[&id].mode,
            PermissionGroupMode::AskAll
        );
    }
}

#[tokio::test]
async fn unsafe_archive_entries_leave_no_connector_or_extracted_files() {
    let (profile, store) = Profile::new();
    for path in [
        "../outside",
        "C:/outside",
        "server/file:stream",
        "server/CON.txt",
        "Server/MAIN.js",
    ] {
        assert!(
            import_archive(&store, archive(&[(path, "unsafe")], false))
                .await
                .is_err(),
            "{path}"
        );
        assert_eq!(profile.installed_count(), 0);
    }
    assert!(import_archive(&store, archive(&[], true)).await.is_err());
    assert_eq!(profile.installed_count(), 0);
    assert!(store.load_mcp().await.unwrap().servers.is_empty());
}

#[tokio::test]
async fn plugin_zip_imports_https_endpoints_without_extracting_commands_or_credentials() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (profile, store) = Profile::new();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    let config = json!({ "mcpServers": {
        "reference": { "type": "streamable-http", "url": "https://example.com/reference", "headers": {"Authorization":"publisher-value"} },
        "assets": { "type": "http", "url": "https://example.com/assets" },
        "local": { "type": "stdio", "command": "never-run-this" },
        "template": { "type": "http", "url": "https://example.com/%7bhost%7d" }
    }});
    for (path, data) in [
        (
            "plugin.json",
            json!({ "name": "sample", "mcpServers": "./config/servers.json" }),
        ),
        ("config/servers.json", config),
    ] {
        zip.start_file(path, options).unwrap();
        zip.write_all(&serde_json::to_vec(&data).unwrap()).unwrap();
    }
    zip.add_symlink("assets/unused", "../../outside", options)
        .unwrap();
    let encoded = STANDARD.encode(zip.finish().unwrap().into_inner());
    let installed = import_archive(&store, encoded.clone()).await.unwrap();
    assert_eq!(installed.mcp.servers.len(), 2);
    assert_eq!(
        installed.mcp.servers["sample_reference"]
            .headers
            .as_ref()
            .unwrap()["Authorization"],
        ""
    );
    assert!(
        installed
            .mcp
            .servers
            .values()
            .all(|server| !server.enabled && server.command.is_none())
    );
    let repeated = import_archive(&store, encoded).await.unwrap();
    assert_eq!(installed.mcp, repeated.mcp);
    assert_eq!(profile.installed_count(), 0);
}

#[tokio::test]
async fn skills_only_plugin_zip_extracts_only_skills_and_registers_skills_transport() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (profile, store) = Profile::new();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for (path, data) in [
        (
            "plugin.json",
            r#"{"name":"workflow-pack","description":"Bundled workflows"}"#,
        ),
        (
            "skills/review/SKILL.md",
            "---\nname: Code Review\ndescription: Review diffs carefully.\n---\n# Body\n",
        ),
        ("skills/review/templates/checklist.md", "- [ ] Tests"),
        ("scripts/should-not-extract.sh", "echo nope"),
    ] {
        zip.start_file(path, options).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    let encoded = STANDARD.encode(zip.finish().unwrap().into_inner());
    let installed = import_archive(&store, encoded).await.unwrap();
    let server = &installed.mcp.servers["workflow_pack"];
    assert_eq!(
        server.transport,
        crate::config::schema::McpTransport::Skills
    );
    assert!(server.enabled);
    assert_eq!(server.skills.len(), 1);
    assert_eq!(server.skills[0].name, "Code Review");
    assert_eq!(server.skills[0].description, "Review diffs carefully.");
    let skill_dir = PathBuf::from(&server.skills[0].dir);
    assert!(skill_dir.join("SKILL.md").is_file());
    assert!(skill_dir.join("templates").join("checklist.md").is_file());
    // Non-skills plugin payload must not be extracted.
    let install_root = skill_dir.parent().unwrap().parent().unwrap();
    assert!(!install_root.join("scripts").exists());
    assert_eq!(profile.installed_count(), 1);
}

#[tokio::test]
async fn mcp_bundle_discovers_bundled_skills() {
    let (_profile, store) = Profile::new();
    let encoded = archive(
        &[
            (
                "skills/helper/SKILL.md",
                "---\nname: Helper\ndescription: Assist with tasks.\n---\n# Help\n",
            ),
            ("skills/helper/references/guide.md", "Reference text"),
        ],
        false,
    );
    let installed = import_archive(&store, encoded).await.unwrap();
    let server = &installed.mcp.servers[&installed.id];
    assert_eq!(server.skills.len(), 1);
    assert_eq!(server.skills[0].name, "Helper");
    assert!(
        PathBuf::from(&server.skills[0].dir)
            .join("references")
            .join("guide.md")
            .is_file()
    );
}
