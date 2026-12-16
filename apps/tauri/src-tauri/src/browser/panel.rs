//! Floating chrome is a separate trusted sibling WebView. It overlaps just the
//! panel rectangle and leaves the live page at its original bounds underneath.

use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::{
    Manager, PhysicalPosition, PhysicalSize, Rect, Webview, WebviewUrl, Window,
    webview::{PageLoadEvent, WebviewBuilder},
};

use super::{Bounds, Result, notify};

#[derive(Clone, Default)]
pub(super) struct Panels(Arc<Mutex<HashMap<String, String>>>);

impl Panels {
    pub(super) fn forget(&self, owner: &str) {
        self.0.lock().unwrap().remove(owner);
    }
}

fn label(owner: &str) -> String {
    format!("browser-panel-{owner}")
}

pub(super) fn show(panels: &Panels, window: &Window, params: &Value) -> Result<Value> {
    let bounds: Bounds =
        serde_json::from_value(params["bounds"].clone()).map_err(|e| e.to_string())?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    if bounds.x >= size.width || bounds.y >= size.height || bounds.width == 0 || bounds.height == 0
    {
        return Err("Invalid browser panel bounds.".into());
    }
    let position = PhysicalPosition::new(bounds.x as i32, bounds.y as i32);
    let size = PhysicalSize::new(
        bounds.width.min(size.width - bounds.x),
        bounds.height.min(size.height - bounds.y),
    );
    let name = label(window.label());
    let model = params
        .get("model")
        .filter(|model| model.is_object())
        .ok_or("Missing browser panel model.")?;
    let data = serde_json::to_string(&model.to_string()).map_err(|e| e.to_string())?;
    panels
        .0
        .lock()
        .unwrap()
        .insert(window.label().to_owned(), data.clone());
    let script = update_script(&data);

    if let Some(view) = window.get_webview(&name) {
        view.set_bounds(Rect {
            position: position.into(),
            size: size.into(),
        })
        .map_err(|e| e.to_string())?;
        view.eval(script).map_err(|e| e.to_string())?;
    } else {
        // The toolbar serializes requests. Subsequent updates merge with the
        // initial model in the page, including while its modules are loading.
        let origin = window
            .get_webview(window.label())
            .and_then(|view| view.url().ok())
            .ok_or("The Browser panel has no application origin.")?;
        let owner = window.label().to_owned();
        let panels = panels.clone();
        let builder = WebviewBuilder::new(&name, WebviewUrl::App("browser-panel.html".into()))
            .focused(false)
            .devtools(false)
            .disable_drag_drop_handler()
            .initialization_script(format!("window.__operonBrowserPanel = JSON.parse({data});"))
            .on_navigation(move |url| {
                url.path() == "/browser-panel.html"
                    && url.scheme() == origin.scheme()
                    && url.host_str() == origin.host_str()
                    && url.port_or_known_default() == origin.port_or_known_default()
            })
            .on_page_load(move |view, event| {
                if matches!(event.event(), PageLoadEvent::Finished) {
                    let data = panels.0.lock().unwrap().get(&owner).cloned();
                    if let Some(data) = data {
                        let _ = view.eval(update_script(&data));
                        let _ = view.set_focus();
                    }
                }
            });
        window
            .add_child(builder, position, size)
            .map_err(|e| e.to_string())?;
    }
    Ok(Value::Null)
}

fn update_script(data: &str) -> String {
    format!(
        r#"window.__operonBrowserPanel = JSON.parse({data}); window.dispatchEvent(
      new CustomEvent("operon-browser-panel", {{ detail: window.__operonBrowserPanel }}))"#
    )
}

pub(super) fn hide(panels: &Panels, window: &Window) -> Result<Value> {
    panels.forget(window.label());
    if let Some(view) = window.get_webview(&label(window.label())) {
        view.close().map_err(|e| e.to_string())?;
    }
    Ok(Value::Null)
}

pub(crate) fn action(view: &Webview, action: &str, id: Option<u64>, token: u64) -> Result<()> {
    let owner = view.window();
    if view.label() != label(owner.label())
        || !matches!(
            action,
            "close" | "dismiss" | "back" | "security" | "data" | "permissions" | "clear" | "reveal"
        )
    {
        return Err("Unknown browser panel action.".into());
    }
    notify(
        view.app_handle(),
        owner.label(),
        "browser.panel_action",
        json!({ "action": action, "id": id, "token": token }),
    );
    Ok(())
}
