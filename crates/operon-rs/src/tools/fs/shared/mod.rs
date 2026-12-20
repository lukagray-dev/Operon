//! Shared helpers for filesystem (`fs_tools`) and memory (`memory_*`) tools.
//!
//! Separated cleanly by single responsibility:
//! - `range`: `#start-end` / `#start-EOF` line parsing and 1,000-line context-window capping.
//! - `binary`: 8 KB NUL-byte & binary extension detection plus binary byte unit formatting.
//! - `similarity`: closest-filename suggestions when a target file does not exist.
//! - `seek_sequence`: Codex-inspired 6-pass fuzzy line-sequence matcher & hunk applier.

use std::path::Path;

use ignore::WalkBuilder;

pub mod binary;
pub mod range;
pub mod seek_sequence;
pub mod similarity;

/// Builds an `ignore::WalkBuilder` that follows **only** the repository's `.gitignore` files.
///
/// - Never leaks unrelated parent `.gitignore` files above the `.git` root (or above `root`
///   itself when `root` is not inside a git repository, e.g. standalone folders or temp dirs).
/// - Does not hard-skip `target/` or `node_modules/`; omits only `.git/` internal metadata.
#[must_use]
pub fn build_repo_walker(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .parents(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(false)
        .ignore(false)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git");

    // If `root` is a subdirectory inside a git repo, explicitly attach `.gitignore` files
    // between the repo root and `root`'s parent without walking past `.git`.
    let repo_root = root
        .ancestors()
        .find(|dir| dir.join(".git").exists());
    if let Some(repo) = repo_root
        && repo != root
    {
        for ancestor in root.ancestors().skip(1) {
            let gi = ancestor.join(".gitignore");
            if gi.is_file() {
                let _ = builder.add_ignore(gi);
            }
            if ancestor == repo {
                break;
            }
        }
    }

    builder
}
