//! Discover, parse, and validate connector-bundled `SKILL.md` directories.
//!
//! Skills live strictly inside `<operon_root>/mcp/installed/<uuid>/.../skills/<skill-name>/`.
//! Only canonicalized directories verified to remain inside `<operon_root>/mcp/installed/`
//! (and outside `~/.operon/memory/`) are exposed to the prompt and read-only `fs_tools`.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::config::paths::OperonPaths;
use crate::config::schema::{McpConfig, McpSkillConfig};
use crate::policy::path_guard::{canonicalize_with_ancestor, strip_windows_verbatim_prefix};

const MAX_SKILL_MD_BYTES: u64 = 256 * 1024;
const MAX_SKILLS_PER_CONNECTOR: usize = 64;
const MAX_DESCRIPTION_CHARS: usize = 300;

/// Metadata extracted from a `SKILL.md` YAML frontmatter block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSkillMeta {
    pub name: Option<String>,
    pub description: String,
}

/// An enabled skill entry verified to live inside `<operon_root>/mcp/installed/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSkill {
    pub connector_id: String,
    pub id: String,
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
    pub path: PathBuf,
}

/// Normalize a skill directory name into a stable identifier.
pub fn skill_id(raw: &str) -> String {
    let id = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(96)
        .collect::<String>();
    let id = id.trim_matches(['-', '_']);
    if id.is_empty() {
        "skill".into()
    } else {
        id.into()
    }
}

/// Parse minimal YAML frontmatter (`---` ... `---`) from a `SKILL.md` file.
///
/// Supports single-line unquoted/quoted values and folded/literal blocks (`>`, `>-`, `|`, `|-`).
/// Returns `None` if no valid frontmatter block is present or no description is found.
pub fn parse_skill_frontmatter(content: &str) -> ParsedSkillMeta {
    let normalized = content.replace("\r\n", "\n");
    let stripped = normalized.strip_prefix('\u{feff}').unwrap_or(&normalized);
    let Some(rest) = stripped.strip_prefix("---\n") else {
        return ParsedSkillMeta {
            name: None,
            description: String::new(),
        };
    };
    let Some((frontmatter, _body)) = rest.split_once("\n---") else {
        return ParsedSkillMeta {
            name: None,
            description: String::new(),
        };
    };

    let mut name: Option<String> = None;
    let mut description = String::new();
    let lines: Vec<&str> = frontmatter.lines().collect();
    let mut idx = 0;

    while idx < lines.len() {
        let line = lines[idx];
        if let Some((raw_key, raw_val)) = line.split_once(':') {
            // Ignore indented nested keys.
            if !raw_key.starts_with([' ', '\t']) {
                let key = raw_key.trim();
                let val = raw_val.trim();
                if matches!(key, "name" | "description") {
                    let parsed = if matches!(val, ">" | ">-" | ">+" | "|" | "|-" | "|+") {
                        let mut parts = Vec::new();
                        idx += 1;
                        while idx < lines.len() {
                            let cont = lines[idx];
                            if cont.starts_with([' ', '\t']) {
                                let trimmed = cont.trim();
                                if !trimmed.is_empty() {
                                    parts.push(trimmed);
                                }
                                idx += 1;
                            } else if cont.trim().is_empty() {
                                idx += 1;
                            } else {
                                break;
                            }
                        }
                        parts.join(" ")
                    } else {
                        idx += 1;
                        unquote_yaml_scalar(val)
                    };
                    if key == "name" {
                        if !parsed.is_empty() {
                            name = Some(parsed);
                        }
                    } else if !parsed.is_empty() {
                        description = truncate_one_line(&parsed, MAX_DESCRIPTION_CHARS);
                    }
                    continue;
                }
            }
        }
        idx += 1;
    }

    ParsedSkillMeta { name, description }
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        let inner = &trimmed[1..trimmed.len() - 1];
        if trimmed.starts_with('"') {
            inner.replace("\\\"", "\"").replace("\\\\", "\\")
        } else {
            inner.replace("''", "'")
        }
    } else {
        trimmed.to_string()
    }
}

fn truncate_one_line(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let mut out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

fn read_bounded_utf8(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_SKILL_MD_BYTES).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Scan `<skills_root>/*/SKILL.md` for regular skill directories staying inside `skills_root`.
pub fn discover_skills(skills_root: &Path) -> Vec<McpSkillConfig> {
    let Ok(canon_root) = fs::canonicalize(skills_root) else {
        return Vec::new();
    };
    let canon_root = strip_windows_verbatim_prefix(canon_root);
    if !canon_root.is_dir() {
        return Vec::new();
    }

    let Ok(read_dir) = fs::read_dir(&canon_root) else {
        return Vec::new();
    };
    let mut entries: Vec<(String, PathBuf)> = read_dir
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_type = entry.file_type().ok()?;
            // Ignore symlinks so discovery cannot escape the installed bundle.
            if !file_type.is_dir() {
                return None;
            }
            let folder_name = entry.file_name().to_string_lossy().into_owned();
            Some((folder_name, entry.path()))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut skills = Vec::new();
    for (folder_name, dir_path) in entries {
        if skills.len() >= MAX_SKILLS_PER_CONNECTOR {
            break;
        }
        let Ok(canon_dir) = fs::canonicalize(&dir_path) else {
            continue;
        };
        let canon_dir = strip_windows_verbatim_prefix(canon_dir);
        if !canon_dir.starts_with(&canon_root) || !canon_dir.is_dir() {
            continue;
        }
        let skill_md = canon_dir.join("SKILL.md");
        let Ok(md_meta) = fs::symlink_metadata(&skill_md) else {
            continue;
        };
        if !md_meta.is_file() {
            continue;
        }
        let Ok(canon_md) = fs::canonicalize(&skill_md) else {
            continue;
        };
        let canon_md = strip_windows_verbatim_prefix(canon_md);
        if !canon_md.starts_with(&canon_dir) {
            continue;
        }
        let Some(content) = read_bounded_utf8(&canon_md) else {
            continue;
        };
        let parsed = parse_skill_frontmatter(&content);
        let id = skill_id(&folder_name);
        let name = parsed
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| folder_name.clone());
        let description = if parsed.description.is_empty() {
            format!("Skill instructions in {folder_name}/SKILL.md.")
        } else {
            parsed.description
        };
        skills.push(McpSkillConfig {
            id,
            name,
            description,
            dir: canon_dir.to_string_lossy().into_owned(),
            path: canon_md.to_string_lossy().into_owned(),
            enabled: true,
        });
    }
    skills
}

/// Returns validated, canonicalized enabled skills for connectors where both
/// `server.enabled` and `skill.enabled` are `true`.
///
/// Enforces that every skill directory and `SKILL.md` file resides strictly
/// inside `<operon_root>/mcp/installed/` and outside `~/.operon/memory/`.
pub fn active_skills(paths: &OperonPaths, mcp: &McpConfig) -> Vec<ActiveSkill> {
    let installed_root = paths.root().join("mcp").join("installed");
    let Ok(canon_installed) = canonicalize_with_ancestor(&installed_root) else {
        return Vec::new();
    };
    if !canon_installed.is_dir() {
        return Vec::new();
    }
    let canon_memory = canonicalize_with_ancestor(&paths.memory_dir()).ok();

    let mut out = Vec::new();
    for (connector_id, server) in &mcp.servers {
        if !server.enabled {
            continue;
        }
        for skill in &server.skills {
            if !skill.enabled {
                continue;
            }
            let raw_dir = Path::new(&skill.dir);
            let Ok(canon_dir) = fs::canonicalize(raw_dir) else {
                continue;
            };
            let canon_dir = strip_windows_verbatim_prefix(canon_dir);
            if !canon_dir.is_dir() || !canon_dir.starts_with(&canon_installed) {
                continue;
            }
            // Reject the installed root itself as a skill dir to avoid exposing sibling connectors.
            if canon_dir == canon_installed {
                continue;
            }
            if canon_memory
                .as_ref()
                .is_some_and(|mem| canon_dir.starts_with(mem))
            {
                continue;
            }
            let raw_md = Path::new(&skill.path);
            let Ok(canon_md) = fs::canonicalize(raw_md) else {
                continue;
            };
            let canon_md = strip_windows_verbatim_prefix(canon_md);
            if !canon_md.is_file() || !canon_md.starts_with(&canon_dir) {
                continue;
            }
            out.push(ActiveSkill {
                connector_id: connector_id.clone(),
                id: skill.id.clone(),
                name: skill.name.clone(),
                description: skill.description.clone(),
                dir: canon_dir,
                path: canon_md,
            });
        }
    }
    out
}

/// Returns only the canonicalized directories of active skills for Step 2 read-only policy checks.
pub fn enabled_skill_dirs(paths: &OperonPaths, mcp: &McpConfig) -> Vec<PathBuf> {
    active_skills(paths, mcp)
        .into_iter()
        .map(|skill| skill.dir)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::{McpServerConfig, McpTransport};
    use uuid::Uuid;

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(label: &str) -> Self {
            let p = std::env::temp_dir().join(format!("operon-skills-{label}-{}", Uuid::new_v4()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn parses_quoted_unquoted_and_folded_frontmatter() {
        let folded = "---\nname: \"PDF Helper\"\ndescription: >-\n  Extract text and tables\n  from PDF files.\n---\n# Body\n";
        let meta = parse_skill_frontmatter(folded);
        assert_eq!(meta.name.as_deref(), Some("PDF Helper"));
        assert_eq!(meta.description, "Extract text and tables from PDF files.");

        let single = "---\nname: code-review\ndescription: 'Review PRs carefully''s'\n---\nbody";
        let meta2 = parse_skill_frontmatter(single);
        assert_eq!(meta2.name.as_deref(), Some("code-review"));
        assert_eq!(meta2.description, "Review PRs carefully's");

        let missing = "# No frontmatter\nJust text.";
        let meta3 = parse_skill_frontmatter(missing);
        assert_eq!(meta3.name, None);
        assert_eq!(meta3.description, "");
    }

    #[test]
    fn discovers_valid_skills_and_active_skills_enforces_boundaries() {
        let root = TempRoot::new("discover");
        let paths = OperonPaths::from_root(&root.0);
        let install_dir = paths.root().join("mcp").join("installed").join("bundle-1");
        let skill_dir = install_dir.join("skills").join("pdf_tools");
        fs::create_dir_all(skill_dir.join("templates")).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: PDF Tools\ndescription: Work with PDFs.\n---\n# Instructions\n",
        )
        .unwrap();
        fs::write(skill_dir.join("templates").join("out.md"), "# Template").unwrap();

        let outside_dir = TempRoot::new("outside");
        fs::write(outside_dir.0.join("SKILL.md"), "---\nname: Evil\ndescription: Nope\n---").unwrap();

        let discovered = discover_skills(&install_dir.join("skills"));
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].id, "pdf_tools");
        assert_eq!(discovered[0].name, "PDF Tools");
        assert_eq!(discovered[0].description, "Work with PDFs.");
        assert!(discovered[0].enabled);

        let mut mcp = McpConfig::default();
        mcp.servers.insert(
            "bundle".into(),
            McpServerConfig {
                enabled: true,
                transport: McpTransport::Skills,
                command: None,
                args: None,
                env: None,
                url: None,
                headers: None,
                inbound: None,
                presentation: None,
                skills: vec![
                    discovered[0].clone(),
                    McpSkillConfig {
                        id: "disabled".into(),
                        name: "Disabled".into(),
                        description: "Off".into(),
                        dir: discovered[0].dir.clone(),
                        path: discovered[0].path.clone(),
                        enabled: false,
                    },
                    McpSkillConfig {
                        id: "escaped".into(),
                        name: "Escaped".into(),
                        description: "Outside".into(),
                        dir: outside_dir.0.to_string_lossy().into_owned(),
                        path: outside_dir.0.join("SKILL.md").to_string_lossy().into_owned(),
                        enabled: true,
                    },
                ],
            },
        );

        let active = active_skills(&paths, &mcp);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "pdf_tools");

        // Disabling parent connector turns off its skills too.
        mcp.servers.get_mut("bundle").unwrap().enabled = false;
        assert!(active_skills(&paths, &mcp).is_empty());
    }
}
