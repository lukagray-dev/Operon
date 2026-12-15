//! Binary file detection (8 KB NUL-byte scan + extension guard) and binary byte formatting.
//!
//! What this file does:
//! - Detects non-UTF8 / binary files by inspecting file extensions and scanning the first
//!   8 KB of raw bytes for NUL (`0x00`) bytes.
//! - Formats file and directory byte counts in binary units (`B`, `KB`, `MB`, `GB`) matching
//!   `docs/TOOLS-AND-RESEARCH.md` §2.2.
//!
//! How it connects:
//! - Used by `tools::fs::{read_files, list_dir, grep_search, view_media, write_file}`.

use std::path::Path;

/// Number of leading bytes scanned for `0x00` NUL bytes when checking for binary content.
pub const BINARY_PROBE_BYTES: usize = 8 * 1024;

/// Common binary file extensions rejected by text reading/searching tools.
const BINARY_EXTENSIONS: &[&str] = &[
    "exe", "dll", "so", "dylib", "apk", "ipa", "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico",
    "mp4", "webm", "mov", "avi", "mkv", "mp3", "wav", "ogg", "flac", "zip", "tar", "gz", "bz2",
    "xz", "7z", "rar", "pdf", "wasm", "bin", "dat", "o", "a", "lib", "pdb", "class", "jar", "woff",
    "woff2", "ttf", "otf", "eot", "sqlite", "db", "media",
];

/// Returns the best-effort MIME hint for known binary/media extensions.
#[must_use]
pub fn guess_binary_mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        "zip" | "jar" | "apk" | "ipa" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Returns `true` if `path` has a known binary extension.
#[must_use]
pub fn has_binary_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    BINARY_EXTENSIONS.contains(&lower.as_str())
}

/// Returns `true` if the leading 8 KB of `bytes` contains any NUL (`0x00`) byte.
#[must_use]
pub fn has_nul_in_prefix(bytes: &[u8]) -> bool {
    let probe_len = bytes.len().min(BINARY_PROBE_BYTES);
    bytes[..probe_len].contains(&0x00)
}

/// Returns `true` when `path` or its leading bytes indicate a binary file.
#[must_use]
pub fn is_binary_file_bytes(path: &Path, bytes: &[u8]) -> bool {
    has_binary_extension(path) || has_nul_in_prefix(bytes)
}

/// Formats `bytes` into concise binary units (`B`, `KB`, `MB`, `GB`) matching `list_dir` output.
#[must_use]
pub fn format_human_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;

    if bytes < KB {
        format!("{bytes}B")
    } else if bytes < MB {
        format_unit(bytes as f64 / KB as f64, "KB")
    } else if bytes < GB {
        format_unit(bytes as f64 / MB as f64, "MB")
    } else {
        format_unit(bytes as f64 / GB as f64, "GB")
    }
}

fn format_unit(val: f64, suffix: &str) -> String {
    let rounded = (val * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < f64::EPSILON {
        format!("{}{}", rounded as u64, suffix)
    } else {
        format!("{rounded:.1}{suffix}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_binary_extensions_and_nul_bytes() {
        assert!(has_binary_extension(Path::new("assets/logo.png")));
        assert!(!has_binary_extension(Path::new("src/lib.rs")));
        assert!(has_nul_in_prefix(b"ELF\x00binary"));
        assert!(!has_nul_in_prefix(b"fn main() {}\n"));
        assert_eq!(guess_binary_mime(Path::new("ui.PNG")), "image/png");
    }

    #[test]
    fn formats_human_readable_binary_sizes() {
        assert_eq!(format_human_size(2), "2B");
        assert_eq!(format_human_size(14 * 1024), "14KB");
        assert_eq!(format_human_size(7 * 1024 * 1024), "7MB");
        assert_eq!(format_human_size(1_610_612_736), "1.5GB");
    }
}
