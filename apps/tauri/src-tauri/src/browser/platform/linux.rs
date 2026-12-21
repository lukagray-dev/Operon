//! GTK adapter. WebKitGTK provides a named world for the picker and a native
//! snapshot of the visible page, including cross-origin frame pixels.

use super::{Result, receive};
use base64::{Engine, engine::general_purpose::STANDARD};
use javascriptcore::ValueExt;
use serde_json::{Value, json};
use tauri::Webview;
use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt, gio};

pub(in crate::browser) async fn state(view: &Webview) -> Result<Value> {
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let engine = platform.inner();
        let _ = send.send(Ok(json!({
            "url": engine.uri().as_deref().unwrap_or(""),
            "title": engine.title().as_deref().unwrap_or(""),
            "back": engine.can_go_back(),
            "forward": engine.can_go_forward(),
            "loading": engine.is_loading(),
        })));
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

pub(in crate::browser) async fn navigation(view: &Webview, action: &str) -> Result<()> {
    let action = action.to_owned();
    view.with_webview(move |platform| {
        let engine = platform.inner();
        match action.as_str() {
            "browser.back" => engine.go_back(),
            "browser.forward" => engine.go_forward(),
            "browser.reload" => engine.reload(),
            "browser.stop" => engine.stop_loading(),
            _ => unreachable!("validated browser navigation action"),
        }
    })
    .map_err(|e| e.to_string())
}

pub(in crate::browser) async fn eval(view: &Webview, script: &str) -> Result<Value> {
    let (send, response) = tokio::sync::oneshot::channel();
    let script = script.to_owned();
    view.with_webview(move |platform| {
        platform.inner().evaluate_javascript(
            &script,
            Some("operon-picker"),
            None,
            gio::Cancellable::NONE,
            move |result| {
                let result = result.map_err(|e| e.to_string()).and_then(|value| {
                    let text = value
                        .to_json(0)
                        .ok_or("The browser script did not return JSON.")?;
                    serde_json::from_str(&text).map_err(|e| e.to_string())
                });
                let _ = send.send(result);
            },
        );
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

pub(in crate::browser) async fn capture(view: &Webview) -> Result<String> {
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        platform.inner().snapshot(
            SnapshotRegion::Visible,
            SnapshotOptions::NONE,
            gio::Cancellable::NONE,
            move |result| {
                let result = result.map_err(|e| e.to_string()).and_then(|surface| {
                    let mut bytes = Vec::new();
                    surface
                        .write_to_png(&mut bytes)
                        .map_err(|e| e.to_string())?;
                    Ok(STANDARD.encode(bytes))
                });
                let _ = send.send(result);
            },
        );
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

pub(in crate::browser) async fn watch_load_errors(
    view: &Webview,
    tab: std::sync::Arc<super::super::Tab>,
) -> Result<()> {
    view.with_webview(move |platform| {
        platform.inner().connect_load_failed(move |_, _, _, error| {
            if !error.matches(webkit2gtk::NetworkError::Cancelled) {
                *tab.error.lock().unwrap() =
                    Some("The browser could not load this page. Try reloading.".to_owned());
            }
            // Retain WebKit's normal failure behavior.
            false
        });
    })
    .map_err(|e| e.to_string())
}

/// GTK signals downloads on the shared profile context. Filter by the source
/// view so opening a second tab never produces a second destination picker.
pub(in crate::browser) async fn watch_downloads(
    view: &Webview,
    browsers: super::super::Browsers,
    owner: String,
    tab: String,
) -> Result<()> {
    use std::{cell::Cell, path::Path, rc::Rc};
    use tauri::Manager;
    use webkit2gtk::{DownloadExt, URIRequestExt, WebContextExt, glib::prelude::ObjectExt};
    let app = view.app_handle().clone();
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let engine = platform.inner();
        let Some(context) = engine.context() else {
            let _ = send.send(Err(
                "The browser download context is unavailable.".to_owned()
            ));
            return;
        };
        let source_view = engine.downgrade();
        let handler = context.connect_download_started(move |_, download| {
            if source_view
                .upgrade()
                .zip(download.web_view())
                .is_none_or(|(expected, actual)| expected != actual)
            {
                return;
            }
            let record = Rc::new(Cell::new(None));
            download.connect_decide_destination({
                let (browsers, app, owner, tab, record) = (
                    browsers.clone(),
                    app.clone(),
                    owner.clone(),
                    tab.clone(),
                    record.clone(),
                );
                move |download, suggested| {
                    let url = download
                        .request()
                        .and_then(|request| request.uri())
                        .unwrap_or_default();
                    let (id, path) = super::super::downloads::request(
                        &browsers,
                        &app,
                        &owner,
                        &tab,
                        url.as_str(),
                        Path::new(suggested),
                    );
                    if let Some(path) = path.and_then(|path| tauri::Url::from_file_path(path).ok())
                    {
                        record.set(Some(id));
                        download.set_allow_overwrite(false);
                        download.set_destination(path.as_str());
                    } else {
                        super::super::downloads::finish_id(&browsers, &app, &owner, id, false);
                        download.cancel();
                    }
                    true
                }
            });
            download.connect_failed({
                let (browsers, app, owner, record) =
                    (browsers.clone(), app.clone(), owner.clone(), record.clone());
                move |_, _| {
                    if let Some(id) = record.take() {
                        super::super::downloads::finish_id(&browsers, &app, &owner, id, false);
                    }
                }
            });
            download.connect_finished({
                let (browsers, app, owner) = (browsers.clone(), app.clone(), owner.clone());
                move |_| {
                    if let Some(id) = record.take() {
                        super::super::downloads::finish_id(&browsers, &app, &owner, id, true);
                    }
                }
            });
        });
        let context = context.downgrade();
        let _ = engine.add_weak_ref_notify_local(move || {
            if let Some(context) = context.upgrade() {
                context.disconnect(handler);
            }
        });
        let _ = send.send(Ok(()));
    })
    .map_err(|error| error.to_string())?;
    receive(response).await
}

pub(in crate::browser) async fn clear_site_data(view: &Webview, url: &tauri::Url) -> Result<()> {
    use webkit2gtk::{WebsiteDataManagerExt, WebsiteDataManagerExtManual, WebsiteDataTypes};
    let host = url.host_str().ok_or("The site has no host.")?.to_owned();
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let Some(manager) = platform.inner().website_data_manager() else {
            let _ = send.send(Err("The browser data store is unavailable.".into()));
            return;
        };
        let types = WebsiteDataTypes::ALL;
        manager
            .clone()
            .fetch(types, gio::Cancellable::NONE, move |records| {
                let records = match records {
                    Ok(records) => records,
                    Err(error) => {
                        let _ = send.send(Err(error.to_string()));
                        return;
                    }
                };
                let matches: Vec<_> = records
                    .into_iter()
                    .filter(|record| {
                        record
                            .name()
                            .is_some_and(|name| super::matches_site_record(&host, &name))
                    })
                    .collect();
                if matches.is_empty() {
                    let _ = send.send(Ok(()));
                    return;
                }
                let selected: Vec<_> = matches.iter().collect();
                manager.remove(types, &selected, gio::Cancellable::NONE, move |result| {
                    let _ = send.send(result.map_err(|error| error.to_string()));
                });
            });
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

/// Clears only cookies and site storage (excluding HTTP/disk caches).
pub(in crate::browser) async fn clear_all_cookies_and_site_data(view: &Webview) -> Result<()> {
    use webkit2gtk::{WebsiteDataManagerExt, WebsiteDataManagerExtManual, WebsiteDataTypes};
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let Some(manager) = platform.inner().website_data_manager() else {
            let _ = send.send(Err("The browser data store is unavailable.".into()));
            return;
        };
        let types = WebsiteDataTypes::COOKIES
            | WebsiteDataTypes::LOCAL_STORAGE
            | WebsiteDataTypes::SESSION_STORAGE
            | WebsiteDataTypes::INDEXEDDB_DATABASES
            | WebsiteDataTypes::WEBSQL_DATABASES;
        manager.clear(
            types,
            glib::TimeSpan::from_seconds(0),
            gio::Cancellable::NONE,
            move |res| {
                let _ = send.send(res.map_err(|error| error.to_string()));
            },
        );
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}
