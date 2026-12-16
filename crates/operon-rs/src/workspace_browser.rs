//! Explorer and Git Review operations. The bridge calls these on a blocking
//! worker with the session's own workspace, never a root supplied by the viewer.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use serde_json::{Value, json};

use crate::config::{
    PathLockRegistry, atomic::atomic_write_with_permissions, schema::compute_content_hash,
};
use crate::error::{OperonError, Result};
use crate::policy::path_guard::strip_windows_verbatim_prefix;
use crate::tools::fs::shared::binary::is_binary_file_bytes;

const PAGE_SIZE: usize = 500;
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

/// Resolve junctions and symlinks before checking containment. The UI can still
/// display the original relative name of a link in its directory listing.
pub fn canonical(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path)
        .map(strip_windows_verbatim_prefix)
        .map_err(|e| OperonError::io(path, e))
}

pub fn validate_target(path: &Path) -> Result<()> {
    if path
        .components()
        .any(|component| component.as_os_str().eq_ignore_ascii_case(".git"))
    {
        return Err(OperonError::PermissionDenied(
            "Git metadata is unavailable in Explorer".into(),
        ));
    }
    Ok(())
}

fn inside(root: &Path, path: &str) -> Result<PathBuf> {
    let target = canonical(&root.join(path))?;
    validate_target(&target)?;
    if !target.starts_with(root) {
        return Err(OperonError::PermissionDenied(
            "Path leaves the active workspace".into(),
        ));
    }
    Ok(target)
}

fn relative(root: &Path, target: &Path) -> String {
    target
        .strip_prefix(root)
        .unwrap_or(target)
        .to_string_lossy()
        .replace('\\', "/")
}

#[derive(Serialize)]
struct Entry {
    path: String,
    kind: &'static str,
}

/// Enumerate exactly one directory, including dotfiles and ignored build trees.
/// Sort before slicing so a page boundary never depends on OS enumeration order.
pub fn list_directory(root: &Path, path: &str, offset: usize) -> Result<Value> {
    let dir = inside(root, path)?;
    // The backend checks the resolved target, while the tree keeps the path
    // that the user expanded. This preserves the parent of in-project links.
    let display_dir = root.join(path);
    let mut entries = Vec::new();
    for item in fs::read_dir(&dir).map_err(|e| OperonError::io(&dir, e))? {
        let entry = item.map_err(|e| OperonError::io(&dir, e))?;
        if entry.file_name().eq_ignore_ascii_case(".git") {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| OperonError::io(entry.path(), e))?;
        let directory = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
        entries.push(Entry {
            path: relative(root, &display_dir.join(entry.file_name())),
            kind: if directory { "directory" } else { "file" },
        });
    }
    entries.sort_by_cached_key(|entry| (entry.kind, entry.path.to_lowercase(), entry.path.clone()));
    let end = offset.saturating_add(PAGE_SIZE).min(entries.len());
    Ok(
        json!({"entries": &entries[offset.min(end)..end],"next_offset":(end<entries.len()).then_some(end)}),
    )
}

fn decode(path: &Path, bytes: Vec<u8>) -> Result<String> {
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(OperonError::Validation(
            "File exceeds the 2 MiB text preview limit".into(),
        ));
    }
    if is_binary_file_bytes(path, &bytes) {
        return Err(OperonError::Validation(
            "Binary file cannot be previewed as text".into(),
        ));
    }
    String::from_utf8(bytes).map_err(|_| OperonError::Validation("File is not UTF-8 text".into()))
}

/// Bound the read itself because the file can grow after the metadata check.
pub fn read_text(path: &Path) -> Result<String> {
    if !path.is_file() {
        return Err(OperonError::Validation("Expected a regular file".into()));
    }
    let file = fs::File::open(path).map_err(|e| OperonError::io(path, e))?;
    let mut bytes = Vec::new();
    file.take((MAX_TEXT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| OperonError::io(path, e))?;
    decode(path, bytes)
}

/// Compare against the version the editor actually loaded, under the same lock
/// used by agent file edits and other saves. External editors are checked at save time.
pub fn save_text(
    locks: &PathLockRegistry,
    root: &Path,
    path: &str,
    revision: &str,
    text: String,
) -> Result<Value> {
    let target = inside(root, path)?;
    // The desktop editor saves against the canonical identity returned by read.
    // If that path has since become a symlink, require a new read before editing.
    if Path::new(path).is_absolute() && Path::new(path) != target {
        return Err(OperonError::Validation(
            "File location changed. Reopen the file.".into(),
        ));
    }
    let lock = locks.lock_for(&target);
    let _guard = lock.blocking_lock();
    if inside(root, path)? != target {
        return Err(OperonError::Validation(
            "File location changed. Reopen the file.".into(),
        ));
    }
    let current = read_text(&target)?;
    if compute_content_hash(current.as_bytes()) != revision {
        return Err(OperonError::Validation(
            "The file changed on disk. Reload it before saving your edits.".into(),
        ));
    }
    let permissions = fs::metadata(&target)
        .map_err(|e| OperonError::io(&target, e))?
        .permissions();
    if permissions.readonly() {
        return Err(OperonError::PermissionDenied(
            "The file is read-only".into(),
        ));
    }
    if text.contains('\0') {
        return Err(OperonError::Validation(
            "Text files cannot contain NUL bytes".into(),
        ));
    }
    let text = decode(&target, text.into_bytes())?;
    if text != current {
        atomic_write_with_permissions(&target, text.as_bytes(), Some(permissions))?;
    }
    Ok(json!({"revision": compute_content_hash(text.as_bytes())}))
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut command = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["-c", "core.fsmonitor=false", "--literal-pathspecs"])
        .args(args)
        .output()
        .map_err(|e| OperonError::io(root, e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(OperonError::Validation(
            [stderr.trim(), stdout.trim()]
                .into_iter()
                .find(|message| !message.is_empty())
                .unwrap_or("Git command failed")
                .to_owned(),
        ));
    }
    Ok(output.stdout)
}

#[derive(Serialize, Debug)]
struct Change {
    path: String,
    status: &'static str,
    staged: bool,
    unstaged: bool,
    old_path: Option<String>,
    #[serde(skip)]
    code: String,
}

/// Porcelain v1 with NUL separators preserves spaces, quoted names and newlines.
/// It always prints repository-relative names, including for nested workspaces.
fn status(root: &Path) -> Result<(String, Vec<Change>)> {
    let prefix = String::from_utf8(git(root, &["rev-parse", "--show-prefix"])?)
        .map_err(|_| OperonError::Validation("Invalid workspace encoding".into()))?
        .trim_end_matches(['\r', '\n'])
        .to_owned();
    let bytes = git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--renames",
            "--",
            ".",
        ],
    )?;
    let output = std::str::from_utf8(&bytes)
        .map_err(|_| OperonError::Validation("Git returned a non-UTF-8 path".into()))?;
    let mut fields = output.split_terminator('\0');
    let mut files = Vec::new();
    while let Some(field) = fields.next() {
        let Some(code) = field.get(..2) else { continue };
        let old_path = if code.contains(['R', 'C']) {
            fields
                .next()
                .and_then(|old| old.strip_prefix(&prefix))
                .map(String::from)
        } else {
            None
        };
        let Some(path) = field.get(3..).and_then(|s| s.strip_prefix(&prefix)) else {
            continue;
        };
        let status = match code {
            "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU" => "conflicted",
            "??" => "untracked",
            s if s.contains('R') => "renamed",
            s if s.contains('D') => "deleted",
            s if s.contains('A') => "added",
            _ => "modified",
        };
        files.push(Change {
            path: path.into(),
            status,
            staged: !code.starts_with([' ', '?']),
            unstaged: !code.ends_with(' '),
            old_path,
            code: code.into(),
        });
    }
    Ok((prefix, files))
}

pub fn git_changes(root: &Path) -> Result<Value> {
    let (prefix, files) = status(root)?;
    // A repository-wide commit must match the set of changes Review can display.
    let commit_branch = prefix
        .is_empty()
        .then(|| current_branch(root))
        .transpose()?;
    Ok(json!({"files": files, "commit_branch": commit_branch.flatten()}))
}

fn current_branch(root: &Path) -> Result<Option<String>> {
    // This works for a first commit and returns an empty string on detached HEAD.
    let branch = String::from_utf8(git(root, &["branch", "--show-current"])?)
        .map_err(|_| OperonError::Validation("Git branch is not UTF-8".into()))?;
    let branch = branch.trim_end_matches(['\r', '\n']);
    Ok((!branch.is_empty()).then(|| branch.to_owned()))
}

/// Use Git's normal index, identity and hooks. When the user chooses Stage All,
/// staging remains in the index if a later commit step fails.
pub fn git_commit(
    locks: &PathLockRegistry,
    root: &Path,
    branch: &str,
    message: &str,
    include_unstaged: bool,
) -> Result<Value> {
    let lock = locks.lock_for(root);
    let _guard = lock.blocking_lock();
    let message = message.trim();
    if message.is_empty() || message.contains('\0') {
        return Err(OperonError::Validation(
            "Enter a valid commit message".into(),
        ));
    }
    let (prefix, files) = status(root)?;
    if !prefix.is_empty() {
        return Err(OperonError::Validation(
            "Open the repository root to commit from Review".into(),
        ));
    }
    if current_branch(root)?.as_deref() != Some(branch) {
        return Err(OperonError::Validation(
            "Git branch changed. Refresh Review before committing.".into(),
        ));
    }
    if files.iter().any(|file| file.status == "conflicted") {
        return Err(OperonError::Validation(
            "Resolve merge conflicts before committing".into(),
        ));
    }
    if !files
        .iter()
        .any(|file| file.staged || include_unstaged && file.unstaged)
    {
        return Err(OperonError::Validation(
            "No changes to commit in this mode".into(),
        ));
    }
    if include_unstaged {
        git(root, &["add", "-A", "--", "."])?;
    }
    let result = git(root, &["commit", "-m", message]);
    if include_unstaged {
        result.map_err(|error| {
            OperonError::Validation(format!("{error}. Staged changes remain in the Git index."))
        })?;
    } else {
        result?;
    }
    let sha = String::from_utf8_lossy(&git(root, &["rev-parse", "HEAD"])?)
        .trim()
        .to_owned();
    let short = sha.get(..8).unwrap_or(&sha);
    Ok(
        json!({"ok": true, "branch": branch, "commit_sha": sha, "summary": format!("Committed on {branch} ({short}).")}),
    )
}

/// Ask Git for size first so a large historical blob does not enter the preview.
fn blob(root: &Path, spec: &str, path: &str) -> Result<String> {
    let size = git(root, &["cat-file", "-s", spec])?;
    if String::from_utf8_lossy(&size)
        .trim()
        .parse::<usize>()
        .unwrap_or(usize::MAX)
        > MAX_TEXT_BYTES
    {
        return Err(OperonError::Validation(
            "Git blob exceeds the 2 MiB text preview limit".into(),
        ));
    }
    decode(Path::new(path), git(root, &["cat-file", "blob", spec])?)
}

pub fn git_diff(root: &Path, path: &str) -> Result<Value> {
    let (prefix, files) = status(root)?;
    let change = files
        .into_iter()
        .find(|file| file.path == path)
        .ok_or_else(|| {
            OperonError::NotFound("This file no longer has uncommitted changes".into())
        })?;
    if change.status == "conflicted" {
        return Ok(
            json!({"sections":[],"notice":"Unresolved merge conflict. Resolve it in your Git editor."}),
        );
    }
    // Compare each side of the index independently, even when the working tree
    // matches HEAD and the two deltas would otherwise cancel one another.
    let code = change.code;
    let mut sections = Vec::new();
    let index = if code.starts_with('D') || code == "??" {
        String::new()
    } else {
        blob(root, &format!(":{prefix}{path}"), path)?
    };
    if change.staged {
        let original = change.old_path.as_deref().unwrap_or(path);
        let head = if code.starts_with('A') {
            String::new()
        } else {
            blob(root, &format!("HEAD:{prefix}{original}"), original)?
        };
        let title = if original != path {
            format!("Staged · {original} → {path}")
        } else {
            "Staged".to_owned()
        };
        sections.push(json!({"title":title,"before":head,"after":index}));
    }
    if change.unstaged {
        let current = if code.ends_with('D') {
            String::new()
        } else {
            read_text(&inside(root, path)?)?
        };
        sections.push(json!({"title":if code=="??"{"Untracked"}else{"Unstaged"},"before":index,"after":current}));
    }
    Ok(json!({"sections":sections}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// Fixtures are disposable and isolated even when Cargo runs tests concurrently.
    struct Project(PathBuf);
    impl Project {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("operon-viewer-{}", Uuid::new_v4()));
            fs::create_dir(&root).unwrap();
            Self(canonical(&root).unwrap())
        }
        fn repo() -> Self {
            let project = Self::new();
            for args in [
                &["init", "-q"][..],
                &["config", "user.name", "Fixture"],
                &["config", "user.email", "fixture@example.com"],
                &["config", "commit.gpgsign", "false"],
                &["config", "core.autocrlf", "false"],
            ] {
                git(&project.0, args).unwrap();
            }
            project
        }
    }
    impl Drop for Project {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn commit_modes_use_the_real_index_and_keep_partial_staging_intact() {
        let fixture = Project::repo();
        let root = &fixture.0;
        let locks = PathLockRegistry::new();
        let branch = current_branch(root).unwrap().unwrap();
        let tracked = root.join("partially staged.txt");
        fs::write(&tracked, "staged version\n").unwrap();
        git(root, &["add", "--", "partially staged.txt"]).unwrap();
        fs::write(&tracked, "working tree version\n").unwrap();
        fs::write(root.join("new.txt"), "untracked\n").unwrap();

        // A stale branch rejects the request before touching the index.
        assert!(git_commit(&locks, root, "different-branch", "wrong branch", true).is_err());
        let before = git_changes(root).unwrap();
        assert_eq!(before["commit_branch"], branch);
        assert!(
            before["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|file| file["path"] == "new.txt" && file["staged"] == false)
        );

        let first = git_commit(&locks, root, &branch, "Commit staged", false).unwrap();
        assert!(first["commit_sha"].is_string());
        assert_eq!(
            blob(root, "HEAD:partially staged.txt", "partially staged.txt").unwrap(),
            "staged version\n"
        );
        assert_eq!(
            fs::read_to_string(&tracked).unwrap(),
            "working tree version\n"
        );
        assert!(blob(root, "HEAD:new.txt", "new.txt").is_err());
        assert!(git_commit(&locks, root, &branch, "Nothing staged", false).is_err());

        let nested = root.join("subfolder");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("visible.txt"), "nested\n").unwrap();
        assert!(git_changes(&nested).unwrap()["commit_branch"].is_null());
        assert!(git_commit(&locks, &nested, &branch, "Nested", true).is_err());
        git_commit(&locks, root, &branch, "Commit all", true).unwrap();
        assert_eq!(
            blob(root, "HEAD:new.txt", "new.txt").unwrap(),
            "untracked\n"
        );
        assert_eq!(
            blob(root, "HEAD:partially staged.txt", "partially staged.txt").unwrap(),
            "working tree version\n"
        );
        assert!(
            git_changes(root).unwrap()["files"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn tree_reaches_deep_hidden_ignored_and_paginated_entries() {
        let fixture = Project::repo();
        let root = &fixture.0;
        let deep = ".hidden/1/2/3/4/5/6/7/8/9/10";
        fs::create_dir_all(root.join(deep)).unwrap();
        fs::write(root.join(".gitignore"), "ignored\n").unwrap();
        fs::write(root.join("ignored"), "secret").unwrap();
        for index in 0..=PAGE_SIZE {
            fs::write(root.join(deep).join(format!("{index:03}")), "").unwrap();
        }
        let page = list_directory(root, "", 0).unwrap();
        assert_eq!(page["entries"][0]["path"], ".hidden");
        assert_eq!(page["entries"].as_array().unwrap().len(), 3);
        assert_eq!(page["entries"][2]["path"], "ignored");
        let first = list_directory(root, deep, 0).unwrap();
        assert_eq!(first["next_offset"], PAGE_SIZE);
        let last = list_directory(root, deep, PAGE_SIZE).unwrap();
        assert_eq!(last["entries"][0]["path"], format!("{deep}/500"));
        assert!(last["next_offset"].is_null());
        assert!(list_directory(root, "..", 0).is_err());
        assert!(list_directory(root, ".git", 0).is_err());
        assert!(decode(Path::new("binary"), vec![0]).is_err());
        assert!(decode(Path::new("large"), vec![1; MAX_TEXT_BYTES + 1]).is_err());
    }

    #[test]
    fn index_and_worktree_deltas_survive_rename_and_unborn_head() {
        let fixture = Project::repo();
        let root = &fixture.0;
        let dir = root.join("nested");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a b"), "first").unwrap();
        assert_eq!(
            git_changes(&dir).unwrap()["files"][0]["status"],
            "untracked"
        );
        git(root, &["add", "."]).unwrap();
        let diff = git_diff(&dir, "a b").unwrap();
        assert_eq!(diff["sections"][0]["before"], "");
        git(root, &["commit", "-qm", "initial"]).unwrap();
        git(&dir, &["mv", "a b", "renamed"]).unwrap();
        assert_eq!(git_changes(&dir).unwrap()["files"][0]["old_path"], "a b");
        assert_eq!(
            git_diff(&dir, "renamed").unwrap()["sections"][0]["before"],
            "first"
        );
        git(root, &["commit", "-qm", "rename"]).unwrap();
        fs::write(dir.join("renamed"), "second").unwrap();
        git(root, &["add", "."]).unwrap();
        fs::write(dir.join("renamed"), "third").unwrap();
        let diff = git_diff(&dir, "renamed").unwrap();
        assert_eq!(diff["sections"][0]["before"], "first");
        assert_eq!(diff["sections"][0]["after"], "second");
        assert_eq!(diff["sections"][1]["before"], "second");
        assert_eq!(diff["sections"][1]["after"], "third");
        fs::remove_file(dir.join("renamed")).unwrap();
        assert_eq!(
            git_diff(&dir, "renamed").unwrap()["sections"][1]["after"],
            ""
        );
    }

    #[test]
    fn merge_conflict_is_never_presented_as_a_clean_diff() {
        let fixture = Project::repo();
        let root = &fixture.0;
        let commit = |text: &str| {
            fs::write(root.join("file"), text).unwrap();
            git(root, &["add", "file"]).unwrap();
            git(root, &["commit", "-qm", text]).unwrap();
        };
        commit("base");
        git(root, &["checkout", "-qb", "side-one"]).unwrap();
        commit("first");
        git(root, &["checkout", "-qb", "side-two", "HEAD~1"]).unwrap();
        commit("second");
        assert!(git(root, &["merge", "side-one"]).is_err());
        assert_eq!(
            git_changes(root).unwrap()["files"][0]["status"],
            "conflicted"
        );
        assert!(git_diff(root, "file").unwrap()["notice"].is_string());
    }

    #[test]
    fn symlink_or_junction_escaping_workspace_is_blocked() {
        let workspace = Project::new();
        let outside = Project::new();
        fs::write(outside.0.join("secret.txt"), "top secret").unwrap();
        let escape_link = workspace.0.join("escape_link");

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside.0, &escape_link).unwrap();
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let status = Command::new("cmd")
                .creation_flags(0x08000000)
                .args(["/C", "mklink", "/J"])
                .arg(&escape_link)
                .arg(&outside.0)
                .status()
                .unwrap();
            assert!(status.success());
        }

        let err_dir = list_directory(&workspace.0, "escape_link", 0).unwrap_err();
        assert!(matches!(err_dir, OperonError::PermissionDenied(_)));
        let err_file = inside(&workspace.0, "escape_link/secret.txt").unwrap_err();
        assert!(matches!(err_file, OperonError::PermissionDenied(_)));

        let _ = fs::remove_dir(&escape_link);
    }
}
