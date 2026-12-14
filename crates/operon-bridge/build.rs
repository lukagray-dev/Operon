//! Injects build-time `OPERON_RELAY_URL` from environment variables or the gitignored
//! workspace `.env` file when not set via CI secrets.

use std::env;
use std::fs;
use std::path::PathBuf;

const TRACKED_VAR: &str = "OPERON_RELAY_URL";

fn main() {
    println!("cargo:rerun-if-env-changed={TRACKED_VAR}");

    if let Ok(existing) = env::var(TRACKED_VAR)
        && !existing.trim().is_empty()
    {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let Some(env_file) = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(|root| root.join(".env"))
    else {
        return;
    };

    if !env_file.is_file() {
        return;
    }
    println!("cargo:rerun-if-changed={}", env_file.display());

    let Ok(raw) = fs::read_to_string(&env_file) else {
        return;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        let Some((key, val)) = body.split_once('=') else {
            continue;
        };
        if key.trim() == TRACKED_VAR {
            let unquoted = strip_quotes(val.trim());
            if !unquoted.is_empty() {
                println!("cargo:rustc-env={TRACKED_VAR}={unquoted}");
            }
            break;
        }
    }
}

fn strip_quotes(value: &str) -> &str {
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        &value[1..value.len() - 1]
    } else {
        value
    }
}
