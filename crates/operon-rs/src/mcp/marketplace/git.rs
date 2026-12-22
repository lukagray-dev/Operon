//! Inspect a shallow Git tree without checking out files or running repo code.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;

use tokio::io::AsyncReadExt;
use tokio::process::Command;
use uuid::Uuid;

use crate::error::{OperonError, Result};

use super::source::{MAX_FILE_BYTES, invalid};

const MAX_TREE_BYTES: usize = 8 * 1024 * 1024;

pub(super) struct GitTree {
    directory: PathBuf,
    files: HashMap<String, String>,
    local: bool,
}

impl GitTree {
    pub(super) async fn fetch(remote: &str, reference: Option<&str>, local: bool) -> Result<Self> {
        let reference = reference.unwrap_or("HEAD");
        if reference.is_empty()
            || reference.starts_with('-')
            || reference.contains("..")
            || reference
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || ":~^?*[]\\@".contains(c))
        {
            return Err(invalid(
                "Enter a Git branch, tag, or commit for the marketplace ref.",
            ));
        }
        let directory =
            std::env::temp_dir().join(format!("operon-mcp-marketplace-{}", Uuid::new_v4()));
        tokio::fs::create_dir(&directory)
            .await
            .map_err(|err| OperonError::io(&directory, err))?;
        let mut tree = Self {
            directory,
            files: HashMap::new(),
            local,
        };
        tree.command(
            &["init", "--bare", "--template="],
            4096,
            "initialize the temporary Git repository",
        )
        .await?;
        // Remote Git servers that support filtering send only small blobs. Git
        // can also fetch a shallow tree from servers without filter support.
        let mut args = vec!["fetch", "--no-tags", "--no-recurse-submodules", "--depth=1"];
        if !local {
            args.push("--filter=blob:limit=524289");
        }
        args.extend(["--", remote, reference]);
        tree.command(&args, 4096, "fetch the marketplace repository and ref")
            .await?;
        let listing = tree
            .command(
                &["ls-tree", "-rz", "FETCH_HEAD"],
                MAX_TREE_BYTES,
                "read the marketplace Git tree",
            )
            .await?;
        // Use Git object IDs for reads. Repository paths and symlink contents
        // never become OS paths or Git revision expressions.
        tree.files = listing
            .split(|&byte| byte == 0)
            .filter_map(|row| {
                let (meta, name) = std::str::from_utf8(row).ok()?.split_once('\t')?;
                let (mode, hash) = meta.split_once(" blob ")?;
                if !matches!(mode, "100644" | "100755")
                    || !matches!(hash.len(), 40 | 64)
                    || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    return None;
                }
                Some((name.to_owned(), hash.to_owned()))
            })
            .collect();
        Ok(tree)
    }

    pub(super) fn list_prefix(&self, prefix: &str) -> Vec<String> {
        let normalized = prefix.trim_matches('/');
        let mut matches: Vec<String> = self
            .files
            .keys()
            .filter(|path| {
                if normalized.is_empty() {
                    true
                } else {
                    path.starts_with(&format!("{normalized}/"))
                }
            })
            .cloned()
            .collect();
        matches.sort();
        matches
    }

    pub(super) async fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let Some(hash) = self.files.get(path) else {
            return Ok(None);
        };
        self.command(
            &["cat-file", "blob", hash],
            MAX_FILE_BYTES,
            "read a marketplace metadata file",
        )
        .await
        .map(Some)
    }

    async fn command(&self, args: &[&str], limit: usize, action: &str) -> Result<Vec<u8>> {
        let mut command = Command::new("git");
        command
            .current_dir(&self.directory)
            .args([
                "-c",
                "core.hooksPath=.operon-no-hooks",
                "-c",
                "maintenance.auto=false",
                "-c",
                "gc.auto=0",
            ])
            .args(args)
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "Never")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env(
                "GIT_ALLOW_PROTOCOL",
                if self.local { "file" } else { "https:http:ssh" },
            );
        for name in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_INDEX_FILE",
        ] {
            command.env_remove(name);
        }
        #[cfg(target_os = "windows")]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                invalid("Git is required to browse this marketplace source.")
            } else {
                OperonError::Session(format!("Could not start Git to {action}."))
            }
        })?;
        let pipe = child.stdout.take().expect("Git stdout is piped");
        let mut bytes = Vec::new();
        pipe.take((limit + 1) as u64)
            .read_to_end(&mut bytes)
            .await
            .map_err(|err| OperonError::Session(format!("Could not read Git output: {err}")))?;
        if bytes.len() > limit {
            return Err(invalid(
                "Marketplace repository metadata exceeds the size limit.",
            ));
        }
        if !child
            .wait()
            .await
            .map_err(|err| OperonError::Session(format!("Could not wait for Git: {err}")))?
            .success()
        {
            return Err(OperonError::Session(format!(
                "Git could not {action}. Check the source, ref, and your Git access."
            )));
        }
        Ok(bytes)
    }
}

impl Drop for GitTree {
    fn drop(&mut self) {
        // The root was created by this request, under the system temp directory.
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}
