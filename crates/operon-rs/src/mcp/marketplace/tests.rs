//! Catalog fixtures cover portable, Codex-compatible, Git ref and local paths.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;
use uuid::Uuid;

use super::*;
use crate::config::{OperonPaths, bootstrap_operon_dir, schema::mcp::McpMarketplaceSource};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("operon-marketplace-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn write(&self, path: &str, value: Value) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn seed_catalog(repo: &Fixture) {
    repo.write(".agents/plugins/marketplace.json", json!({
        "name":"fixture",
        "plugins":[
            {"name":"docs","source":{"source":"local","path":"./plugins/docs"}},
            {"name":"legacy","source":"./plugins/legacy"},
            {"name":"cli","source":{"source":"npm","package":"@example/cli"}},
            {"name":"outside","source":{"source":"local","path":"../outside"}},
            {"name":"blocked","source":"./plugins/docs","policy":{"installation":"NOT_AVAILABLE"}},
            {"name":"external","source":{"source":"git-subdir","url":"https://example.invalid/plugins.git","path":"./plugins/docs","ref":"main"}},
            {"name":"external-outside","source":{"source":"git-subdir","url":"https://example.invalid/plugins.git","path":"../docs"}},
            {"name":"external-local","source":{"source":"url","url":"file:///tmp/plugins"}}
        ]
    }));
    repo.write(
        "plugins/docs/plugin.json",
        json!({"description":"Search documents","interface":{"displayName":"Docs","logo":"./logo.svg"}}),
    );
    std::fs::write(
        repo.0.join("plugins/docs/logo.svg"),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path fill=\"#3366ff\"/></svg>",
    )
    .unwrap();
    repo.write("plugins/docs/mcp.json", json!({"mcpServers":{
        "docs":{"type":"streamable-http","url":"https://docs.example.com/mcp","headers":{"Authorization":"must-not-leak"}},
        "local":{"command":"never-run-this"}
    }}));
    repo.write(
        "plugins/legacy/.codex-plugin/plugin.json",
        json!({"description":"Search legacy docs"}),
    );
    repo.write(
        "plugins/legacy/.mcp.json",
        json!({"mcpServers":{
            "docs":{"type":"http","url":"https://legacy.example.com/mcp"}
        }}),
    );
}

async fn store_source(
    home: &Fixture,
    repo: &Path,
    reference: Option<&str>,
    sparse: Vec<String>,
) -> ConfigStore {
    let paths = OperonPaths::from_root(&home.0);
    bootstrap_operon_dir(&paths).unwrap();
    let store = ConfigStore::new(paths);
    let mut config = store.load_mcp().await.unwrap();
    config.marketplaces = vec![McpMarketplaceSource {
        source: repo.display().to_string(),
        kind: None,
        git_ref: reference.map(str::to_owned),
        sparse_paths: sparse,
    }];
    store.save_mcp(config).await.unwrap();
    store
}

#[tokio::test]
async fn local_catalog_reads_both_layouts_without_importing_commands_or_secrets() {
    let home = Fixture::new();
    let repo = Fixture::new();
    seed_catalog(&repo);
    let store = store_source(&home, &repo.0, None, Vec::new()).await;
    let page = browse(&store, &repo.0.display().to_string(), None)
        .await
        .unwrap();
    assert_eq!(page.servers.len(), 8);
    assert_eq!(page.servers[0].title.as_deref(), Some("Docs"));
    assert!(
        page.servers[0]
            .icon
            .as_deref()
            .unwrap()
            .starts_with("data:image/svg+xml;base64,")
    );
    assert_eq!(page.servers[0].remotes.len(), 1);
    assert_eq!(page.servers[0].remotes[0].headers[0].name, "Authorization");
    assert_eq!(
        page.servers[1].remotes[0].url,
        "https://legacy.example.com/mcp"
    );
    assert_eq!(page.servers[2].packages[0].identifier, "@example/cli");
    assert!(page.servers[3].remotes.is_empty());
    assert!(page.servers[4].remotes.is_empty());
    assert_eq!(
        page.servers[5].external_git.as_deref(),
        Some("https://example.invalid/plugins.git")
    );
    assert!(
        page.servers[5].remotes.is_empty(),
        "browsing must not fetch external sources"
    );
    assert!(page.servers[6].external_git.is_none());
    assert!(page.servers[7].external_git.is_none());
    assert!(
        resolve(
            &store,
            &repo.0.display().to_string(),
            None,
            "fixture/external",
            "https://changed.example/plugins.git"
        )
        .await
        .is_err()
    );
    assert!(
        !serde_json::to_string(&page)
            .unwrap()
            .contains("must-not-leak")
    );
    assert!(store.load_mcp().await.unwrap().servers.is_empty());
    assert!(
        browse(&store, "https://example.com/unsaved", None)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn git_catalog_honors_saved_ref_and_sparse_paths_without_checkout() {
    let home = Fixture::new();
    let repo = Fixture::new();
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(&repo.0)
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.test",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    git(&["init", "--template="]);
    seed_catalog(&repo);
    git(&["add", "."]);
    git(&["commit", "-m", "Catalog"]);
    git(&["tag", "v1"]);
    repo.write(
        "plugins/docs/mcp.json",
        json!({"mcpServers":{"docs":{"url":"https://changed.example.com/mcp"}}}),
    );
    git(&["add", "."]);
    git(&["commit", "-m", "Change default branch"]);
    let store = store_source(&home, &repo.0, Some("v1"), vec!["plugins/docs".into()]).await;
    let page = browse(&store, &repo.0.display().to_string(), Some("v1"))
        .await
        .unwrap();
    assert_eq!(
        page.servers[0].remotes[0].url,
        "https://docs.example.com/mcp"
    );
    assert!(page.servers[1].remotes.is_empty());
    assert!(
        page.servers[1]
            .setup
            .as_deref()
            .unwrap()
            .contains("sparse paths")
    );
}

#[tokio::test]
async fn local_marketplace_discovers_and_installs_plugin_skills() {
    let home = Fixture::new();
    let root = Fixture::new();
    root.write(
        ".agents/plugins/marketplace.json",
        json!({
            "name": "local-market",
            "plugins": [
                { "name": "skills-only", "source": "./plugins/skills-only", "description": "Pure skills" }
            ]
        }),
    );
    root.write(
        "plugins/skills-only/plugin.json",
        json!({ "name": "skills-only", "description": "Pure skills" }),
    );
    std::fs::create_dir_all(root.0.join("plugins/skills-only/skills/triage/templates")).unwrap();
    std::fs::write(
        root.0.join("plugins/skills-only/skills/triage/SKILL.md"),
        "---\nname: Triage\ndescription: Triage incoming issues.\n---\n# Triage\n",
    )
    .unwrap();
    std::fs::write(
        root.0
            .join("plugins/skills-only/skills/triage/templates/note.md"),
        "# Note template",
    )
    .unwrap();

    let store = store_source(&home, &root.0, None, Vec::new()).await;
    let source = root.0.display().to_string();
    let page = browse(&store, &source, None).await.unwrap();
    assert_eq!(page.servers.len(), 1);
    assert_eq!(page.servers[0].skills.len(), 1);
    assert_eq!(page.servers[0].skills[0].name, "Triage");
    assert_eq!(page.servers[0].setup.as_deref(), Some("Skills-only plugin"));

    let installed = install_plugin(&store, &source, None, "local-market/skills-only", None)
        .await
        .unwrap();
    let server = &installed.mcp.servers[&installed.id];
    assert_eq!(
        server.transport,
        crate::config::schema::McpTransport::Skills
    );
    assert_eq!(server.skills.len(), 1);
    assert!(
        std::path::Path::new(&server.skills[0].dir)
            .join("templates")
            .join("note.md")
            .is_file()
    );
}
