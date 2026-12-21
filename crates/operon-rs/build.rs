//! Injects build-time Google OAuth client credentials from environment variables or
//! the gitignored workspace `.env` file so shipped binaries work with 1-click sign-in.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;

const TRACKED_VARS: &[&str] = &[
    "OPERON_GOOGLE_CLIENT_ID",
    "OPERON_GOOGLE_CLIENT_SECRET",
    "OPERON_FIREBASE_API_KEY",
    "OPERON_FIREBASE_DATABASE_URL",
];

fn main() {
    for var in TRACKED_VARS {
        println!("cargo:rerun-if-env-changed={var}");
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let env_file = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(|root| root.join(".env"));

    let dotenv = match env_file {
        Some(path) if path.is_file() => {
            println!("cargo:rerun-if-changed={}", path.display());
            load_dotenv_file(&path)
        }
        _ => HashMap::new(),
    };

    for var in TRACKED_VARS {
        // Explicit process/CI environment variables always take precedence over `.env`.
        if let Ok(existing) = env::var(var)
            && !existing.trim().is_empty()
        {
            continue;
        }
        if let Some(val) = dotenv.get(*var)
            && !val.trim().is_empty()
        {
            println!("cargo:rustc-env={var}={}", val.trim());
        }
    }
}

fn load_dotenv_file(path: &PathBuf) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(raw) = fs::read_to_string(path) else {
        return map;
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
        let clean_key = key.trim();
        if clean_key.is_empty() {
            continue;
        }
        let clean_val = strip_quotes(val.trim());
        map.insert(clean_key.to_string(), clean_val.to_string());
    }
    map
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
