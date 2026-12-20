//! Browser downloads go through the engine, with a native folder choice for every request.

use serde::Serialize;
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "linux"))]
use tauri::webview::DownloadEvent;
use tauri::{AppHandle, Manager};

use super::{Browsers, notify};

#[derive(Clone, Serialize)]
pub(super) struct Download {
    pub id: usize,
    name: String,
    pub status: &'static str,
    #[serde(skip)]
    owner: String,
    #[serde(skip)]
    tab: String,
    #[cfg(not(target_os = "linux"))]
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

fn filename(suggested: &Path) -> String {
    let name = suggested
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let name: String = name
        .chars()
        .take(100)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = name.trim_matches(['.', ' ']);
    // Windows device names are invalid even with an extension.
    let stem = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    if trimmed.is_empty() {
        "download".into()
    } else if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
    {
        format!("_{trimmed}")
    } else {
        trimmed.into()
    }
}

fn available_path(folder: &Path, name: &str, entries: &[Download]) -> Option<PathBuf> {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(name);
    let suffix = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map_or(String::new(), |ext| format!(".{ext}"));
    for suffix_number in 0.. {
        let file = if suffix_number == 0 {
            name.to_owned()
        } else {
            format!("{stem} ({suffix_number}){suffix}")
        };
        let destination = folder.join(file);
        let reserved = entries.iter().any(|entry| {
            entry.status == "downloading"
                && entry.path.as_ref().is_some_and(|pending| {
                    if cfg!(any(target_os = "windows", target_os = "macos")) {
                        pending
                            .to_string_lossy()
                            .eq_ignore_ascii_case(&destination.to_string_lossy())
                    } else {
                        pending == &destination
                    }
                })
        });
        if !reserved {
            match std::fs::symlink_metadata(&destination) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Some(destination);
                }
                Err(_) => return None,
                Ok(_) => {}
            }
        }
        // Bad or inaccessible folders should not cause the engine thread to spin.
        if suffix_number >= 10_000 {
            break;
        }
    }
    None
}

/// Reserve the destination before telling the native engine to accept the
/// transfer. The picker is out of process and every transfer waits for a choice.
pub(super) fn request(
    browsers: &Browsers,
    app: &AppHandle,
    owner: &str,
    tab: &str,
    _url: &str,
    suggested: &Path,
) -> (usize, Option<PathBuf>) {
    let name = filename(suggested);
    let cfg = browsers.browser_config();
    let default_folder = app.path().download_dir().ok();
    let choice = if !cfg.ask_download_location {
        let configured = (!cfg.default_download_dir.trim().is_empty())
            .then(|| PathBuf::from(cfg.default_download_dir.trim()))
            .filter(|p| p.is_dir());
        match configured.or(default_folder.clone().filter(|p| p.is_dir())) {
            Some(dir) => Ok(Some(dir)),
            None => super::platform::pick_download_folder(
                format!("Select download folder for {name}"),
                default_folder,
            ),
        }
    } else {
        super::platform::pick_download_folder(
            format!("Select download folder for {name}"),
            default_folder,
        )
    };
    let id = browsers.next_id();
    let mut entries = browsers.downloads.lock().unwrap();
    let (status, path) = match choice {
        Ok(Some(folder)) if folder.is_dir() => {
            let path = available_path(&folder, &name, &entries);
            (
                if path.is_some() {
                    "downloading"
                } else {
                    "interrupted"
                },
                path,
            )
        }
        Ok(None) => ("cancelled", None),
        _ => ("interrupted", None),
    };
    entries.push(Download {
        id,
        name: path.as_deref().map_or(name, filename),
        status,
        path: path.clone(),
        owner: owner.to_owned(),
        tab: tab.to_owned(),
        #[cfg(not(target_os = "linux"))]
        url: _url.to_owned(),
    });
    drop(entries);
    notify(app, owner, "browser.downloads", serde_json::Value::Null);
    (id, path)
}

#[cfg(target_os = "linux")]
pub(super) fn finish_id(
    browsers: &Browsers,
    app: &AppHandle,
    owner: &str,
    id: usize,
    success: bool,
) {
    let mut entries = browsers.downloads.lock().unwrap();
    if let Some(entry) = entries
        .iter_mut()
        .find(|entry| entry.id == id && entry.status == "downloading")
    {
        entry.status = if success { "completed" } else { "interrupted" };
    }
    drop(entries);
    notify(app, owner, "browser.downloads", serde_json::Value::Null);
}

#[cfg(not(target_os = "linux"))]
pub(super) fn handle(
    browsers: &Browsers,
    app: &AppHandle,
    owner: &str,
    tab: &str,
    event: DownloadEvent<'_>,
) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => {
            let (_, path) = request(browsers, app, owner, tab, url.as_str(), destination);
            if let Some(path) = path {
                *destination = path;
                true
            } else {
                false
            }
        }
        DownloadEvent::Finished { url, path, success } => {
            let mut entries = browsers.downloads.lock().unwrap();
            let mut candidates = entries.iter_mut().filter(|entry| {
                entry.owner == owner
                    && entry.tab == tab
                    && entry.status == "downloading"
                    && entry.url == url.as_str()
                    && path
                        .as_ref()
                        .is_none_or(|path| entry.path.as_ref() == Some(path))
            });
            if let Some(entry) = candidates.next() {
                if path.is_some() || candidates.next().is_none() {
                    entry.status = if success { "completed" } else { "interrupted" };
                }
            }
            drop(entries);
            notify(app, owner, "browser.downloads", serde_json::Value::Null);
            true
        }
        _ => true,
    }
}

pub(super) fn list(browsers: &Browsers, owner: &str) -> Vec<Download> {
    browsers
        .downloads
        .lock()
        .unwrap()
        .iter()
        .rev()
        .filter(|item| item.owner == owner)
        .cloned()
        .collect()
}

pub(super) fn interrupt(browsers: &Browsers, owner: &str, tab: &str) {
    for entry in browsers.downloads.lock().unwrap().iter_mut() {
        if entry.owner == owner && entry.tab == tab && entry.status == "downloading" {
            entry.status = "interrupted";
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_downloads_reserve_distinct_paths_in_the_selected_folder() {
        let folder =
            std::env::temp_dir().join(format!("operon-download-test-{}", std::process::id()));
        let name = "quarterly report.pdf";
        let first = available_path(&folder, name, &[]).unwrap();
        assert_eq!(first, folder.join(name));

        let pending = Download {
            id: 1,
            name: name.into(),
            status: "downloading",
            owner: "main".into(),
            tab: "rs_tab_1".into(),
            #[cfg(not(target_os = "linux"))]
            url: "https://example.org/report".into(),
            path: Some(first),
        };
        assert_eq!(
            available_path(&folder, name, &[pending]).unwrap(),
            folder.join("quarterly report (1).pdf")
        );
    }

    #[test]
    fn download_names_cannot_select_a_different_folder_or_windows_device() {
        assert_eq!(filename(Path::new("../report.pdf")), "report.pdf");
        assert_eq!(filename(Path::new("NUL.txt")), "_NUL.txt");
        assert_eq!(filename(Path::new("   ")), "download");
        assert_eq!(filename(Path::new("a?b.txt")), "a_b.txt");
    }
}
