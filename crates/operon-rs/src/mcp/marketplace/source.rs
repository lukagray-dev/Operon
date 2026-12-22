//! Resolve saved marketplace references and read only bounded, relative metadata files.

use std::path::{Path, PathBuf};

use tokio::{fs, io::AsyncReadExt};
use url::Url;

use crate::config::{OperonPaths, schema::mcp::McpMarketplaceSource};
use crate::error::{OperonError, Result};

use super::git::GitTree;

pub(super) const MAX_FILE_BYTES: usize = 512 * 1024;

pub(super) enum CatalogSource {
    Local(PathBuf),
    Git(GitTree),
}

impl CatalogSource {
    pub(super) async fn open(paths: &OperonPaths, source: &McpMarketplaceSource) -> Result<Self> {
        let raw = source.source.trim();
        if raw.is_empty() || raw.starts_with('-') || raw.chars().any(char::is_control) {
            return Err(invalid(
                "Enter a Git repository or local marketplace folder.",
            ));
        }
        let (shorthand, shorthand_ref) = raw.split_once('@').unwrap_or((raw, ""));
        let git_ref = source.git_ref.as_deref().or_else(|| {
            (github_shorthand(shorthand) && !shorthand_ref.is_empty()).then_some(shorthand_ref)
        });
        if let Some(remote) = git_url(raw, shorthand)? {
            return Ok(Self::Git(GitTree::fetch(&remote, git_ref, false).await?));
        }
        let path = paths.expand_tilde(raw)?;
        let root = fs::canonicalize(&path)
            .await
            .map_err(|err| OperonError::io(&path, err))?;
        if !fs::metadata(&root)
            .await
            .map_err(|err| OperonError::io(&root, err))?
            .is_dir()
        {
            return Err(invalid("The marketplace source must be a folder."));
        }
        if let Some(reference) = git_ref {
            let portable_root = crate::policy::strip_windows_verbatim_prefix(root);
            let remote = url::Url::from_directory_path(&portable_root)
                .map_err(|_| invalid("Could not resolve the local Git repository."))?;
            return Ok(Self::Git(
                GitTree::fetch(remote.as_str(), Some(reference), true).await?,
            ));
        }
        Ok(Self::Local(root))
    }

    pub(super) async fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Git(tree) => tree.read(path).await,
            Self::Local(root) => read_inside(root, path).await,
        }
    }

    pub(super) async fn list_prefix(&self, prefix: &str) -> Result<Vec<String>> {
        match self {
            Self::Git(tree) => Ok(tree.list_prefix(prefix)),
            Self::Local(root) => {
                let root = root.clone();
                let prefix = prefix.trim_matches('/').to_string();
                tokio::task::spawn_blocking(move || list_local_prefix(&root, &prefix))
                    .await
                    .map_err(|err| OperonError::Session(format!("Marketplace scan failed: {err}")))?
            }
        }
    }
}

/// Normalize separators but reject paths that can escape either a checkout or
/// a local root, including Windows drive paths and alternate data streams.
pub(super) fn relative_path(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    if path.starts_with('/') || path.contains(':') || path.chars().any(char::is_control) {
        return None;
    }
    let mut parts = Vec::new();
    for part in path.split('/') {
        if part == ".." || part.trim_end_matches([' ', '.']) != part && part != "." {
            return None;
        }
        if !part.is_empty() && part != "." {
            parts.push(part);
        }
    }
    Some(parts.join("/"))
}

fn github_shorthand(raw: &str) -> bool {
    raw.split_once('/').is_some_and(|(owner, repo)| {
        [owner, repo].into_iter().all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        })
    })
}

fn git_url(raw: &str, shorthand: &str) -> Result<Option<String>> {
    if github_shorthand(shorthand) {
        return Ok(Some(format!("https://github.com/{shorthand}")));
    }
    let scp = raw.split_once(':').filter(|(host, path)| {
        host.contains('@') && !host.contains('/') && !host.contains('\\') && !path.is_empty()
    });
    let candidate = if let Some((host, path)) = scp {
        format!("ssh://{host}/{path}")
    } else if raw.contains("://") {
        raw.into()
    } else {
        return Ok(None);
    };
    let url = Url::parse(&candidate).map_err(|_| invalid("The Git URL is invalid."))?;
    if !matches!(url.scheme(), "http" | "https" | "ssh")
        || url.host_str().is_none()
        || url.password().is_some()
        || (url.scheme() != "ssh" && !url.username().is_empty())
        || url.username().starts_with('-')
        || url.username().contains('%')
        || url.query().is_some()
        || url.fragment().is_some()
        || scp.is_some_and(|(_, path)| path.starts_with('-'))
    {
        return Err(invalid(
            "Use an HTTP, HTTPS, or SSH Git URL without credentials, a query, or a fragment.",
        ));
    }
    Ok(Some(if scp.is_some() {
        raw.into()
    } else {
        url.into()
    }))
}

async fn read_inside(root: &Path, path: &str) -> Result<Option<Vec<u8>>> {
    let candidate = root.join(path);
    let canonical = match fs::canonicalize(&candidate).await {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(OperonError::io(candidate, err)),
    };
    if !canonical.starts_with(root)
        || !fs::metadata(&canonical)
            .await
            .map_err(|err| OperonError::io(&canonical, err))?
            .is_file()
    {
        return Err(invalid(
            "Marketplace metadata must be a file inside the marketplace folder.",
        ));
    }
    let file = fs::File::open(&canonical)
        .await
        .map_err(|err| OperonError::io(&canonical, err))?;
    let mut bytes = Vec::new();
    file.take((MAX_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .await
        .map_err(|err| OperonError::io(&canonical, err))?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(invalid("Marketplace metadata file is too large."));
    }
    Ok(Some(bytes))
}

const MAX_PREFIX_FILES: usize = 512;

fn list_local_prefix(root: &Path, prefix: &str) -> Result<Vec<String>> {
    let base = if prefix.is_empty() {
        root.to_path_buf()
    } else {
        root.join(prefix)
    };
    let Ok(canon_base) = std::fs::canonicalize(&base) else {
        return Ok(Vec::new());
    };
    if !canon_base.starts_with(root) || !canon_base.is_dir() {
        return Ok(Vec::new());
    }
    let mut stack = vec![canon_base];
    let mut files = Vec::new();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if files.len() >= MAX_PREFIX_FILES {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            // Ignore symlinks so local marketplace scans cannot escape root.
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file()
                && let Ok(rel) = path.strip_prefix(root)
            {
                let normalized = rel
                    .components()
                    .filter_map(|c| match c {
                        std::path::Component::Normal(s) => s.to_str(),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                if !normalized.is_empty() {
                    files.push(normalized);
                }
            }
        }
    }
    files.sort();
    Ok(files)
}

pub(super) fn invalid(message: &str) -> OperonError {
    OperonError::Validation(message.into())
}
