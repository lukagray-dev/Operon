//! Missing-file self-correction helper returning up to 5 closest workspace paths.
//!
//! What this file does:
//! - Walks `workspace_dir` (respecting `.gitignore` and skipping `target/`, `node_modules/`,
//!   `.git/`) and ranks candidate files against a missing target path using basename & suffix
//!   similarity.
//!
//! How it connects:
//! - Called by `tools::fs::read_files` and `tools::fs::edit_file` when a requested file
//!   does not exist, producing `Did you mean: ...?` recovery hints.

use std::path::Path;

use ignore::WalkBuilder;

/// Returns up to `limit` (typically 5) closest relative paths inside `search_root`
/// resembling `missing_raw_path`.
#[must_use]
pub fn suggest_similar_files(
    search_root: &Path,
    missing_raw_path: &str,
    limit: usize,
) -> Vec<String> {
    if !search_root.is_dir() || limit == 0 {
        return Vec::new();
    }

    let cleaned = missing_raw_path
        .trim()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let missing_name = Path::new(&cleaned)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&cleaned)
        .to_string();

    if missing_name.is_empty() {
        return Vec::new();
    }

    let mut builder = WalkBuilder::new(search_root);
    builder
        .hidden(false)
        .git_ignore(true)
        .max_depth(Some(8))
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != ".git" && name != "target" && name != "node_modules"
        });

    let mut scored: Vec<(usize, String)> = Vec::new();
    let mut inspected = 0usize;

    for result in builder.build() {
        let Ok(entry) = result else {
            continue;
        };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        inspected += 1;
        if inspected > 5_000 {
            break;
        }

        let rel = entry
            .path()
            .strip_prefix(search_root)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        let candidate_name = entry
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if candidate_name.is_empty() {
            continue;
        }

        let dist = levenshtein_distance(&missing_name, &candidate_name);
        let contains_bonus = usize::from(
            !(candidate_name.contains(&missing_name) || missing_name.contains(&candidate_name)),
        ) * 2;
        let max_len = missing_name.len().max(candidate_name.len());
        // Only suggest genuinely plausible matches to avoid noisy unrelated filenames.
        if dist <= (max_len / 2).max(3) || contains_bonus == 0 {
            scored.push((dist + contains_bonus, rel));
        }
    }

    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    scored.truncate(limit);
    scored.into_iter().map(|(_, path)| path).collect()
}

fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0; b_chars.len() + 1];

    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    prev[b_chars.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn finds_closest_matching_workspace_filenames() {
        let root = std::env::temp_dir().join(format!("operon-sim-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/atomic.rs"), "").unwrap();
        fs::write(root.join("src/paths.rs"), "").unwrap();
        fs::write(root.join("Cargo.toml"), "").unwrap();

        let hits = suggest_similar_files(&root, "src/atomc.rs", 5);
        assert!(hits.contains(&"src/atomic.rs".to_string()));

        let _ = fs::remove_dir_all(&root);
    }
}
