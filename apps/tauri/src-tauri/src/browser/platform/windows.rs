//! Native WebView2 history and DevTools calls for the specific embedded view.
//! COM handles are used only inside Tauri's UI-thread callbacks.

use serde_json::{Value, json};
use std::{ffi::OsStr, os::windows::ffi::OsStrExt};
use tauri::Webview;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2,
    NavigationCompletedEventHandler,
};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, PCWSTR, w},
};

use super::{Result, receive};

async fn native<T: Send + 'static>(
    view: &Webview,
    work: impl FnOnce(ICoreWebView2) -> windows::core::Result<T> + Send + 'static,
) -> Result<T> {
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |view| {
        // The controller and its COM apartment belong to this callback thread.
        let result = unsafe { view.controller().CoreWebView2() }.and_then(work);
        let _ = send.send(result.map_err(|error| error.to_string()));
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

pub(in crate::browser) async fn state(view: &Webview) -> Result<Value> {
    native(view, |core| unsafe {
        let mut back = windows::core::BOOL::default();
        let mut forward = windows::core::BOOL::default();
        core.CanGoBack(&mut back)?;
        core.CanGoForward(&mut forward)?;
        let mut source = windows::core::PWSTR::null();
        let mut title = windows::core::PWSTR::null();
        core.Source(&mut source)?;
        let source = webview2_com::take_pwstr(source);
        core.DocumentTitle(&mut title)?;
        let title = webview2_com::take_pwstr(title);
        Ok(json!({"url": source, "title": title, "back": back.as_bool(), "forward": forward.as_bool()}))
    }).await
}

pub(in crate::browser) async fn navigation(view: &Webview, action: &str) -> Result<()> {
    let action = action.to_owned();
    native(view, move |core| unsafe {
        match action.as_str() {
            "browser.back" => core.GoBack(),
            "browser.forward" => core.GoForward(),
            "browser.reload" => core.Reload(),
            "browser.stop" => core.Stop(),
            _ => unreachable!("navigation is dispatched through the browser action list"),
        }
    })
    .await
}

async fn cdp(view: &Webview, method: &'static str, params: Value) -> Result<Value> {
    let (send, response) = tokio::sync::oneshot::channel();
    native(view, move |core| {
        let callback =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, result| {
                let output = status.map_err(|error| error.to_string()).and_then(|()| {
                    serde_json::from_str(&result).map_err(|error| error.to_string())
                });
                let _ = send.send(output);
                Ok(())
            }));
        unsafe {
            core.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(params.to_string()),
                &callback,
            )
        }
    })
    .await?;
    receive(response).await
}

pub(in crate::browser) async fn eval(view: &Webview, script: &str) -> Result<Value> {
    let tree = cdp(view, "Page.getFrameTree", json!({})).await?;
    let frame = tree["frameTree"]["frame"]["id"]
        .as_str()
        .ok_or("Browser frame is unavailable.")?;
    let context = cdp(
        view,
        "Page.createIsolatedWorld",
        json!({"frameId": frame, "worldName": "operon-picker"}),
    )
    .await?;
    let result = cdp(
        view,
        "Runtime.evaluate",
        json!({
            "expression": script, "contextId": context["executionContextId"], "returnByValue": true
        }),
    )
    .await?;
    if result.get("exceptionDetails").is_some() {
        return Err("The element picker could not run on this page.".to_owned());
    }
    Ok(result["result"]["value"].clone())
}

pub(in crate::browser) async fn capture(view: &Webview) -> Result<String> {
    let result = cdp(
        view,
        "Page.captureScreenshot",
        json!({"format": "png", "captureBeyondViewport": false}),
    )
    .await?;
    result["data"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "The browser did not return a screenshot.".to_owned())
}

pub(super) fn open(target: &OsStr) -> Result<()> {
    // Pass the URL or directory directly to the OS association handler.
    let value: Vec<u16> = target.encode_wide().chain(Some(0)).collect();
    let status = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(value.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (status.0 as isize) > 32 {
        Ok(())
    } else {
        Err("Windows could not open this location.".to_owned())
    }
}

pub(in crate::browser) async fn watch_load_errors(
    view: &Webview,
    tab: std::sync::Arc<super::super::Tab>,
) -> Result<()> {
    native(view, move |core| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_WEB_ERROR_STATUS, COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
        };
        let handler = NavigationCompletedEventHandler::create(Box::new(move |_, event| {
            tab.loading
                .store(false, std::sync::atomic::Ordering::Relaxed);
            if let Some(event) = event {
                let mut success = windows::core::BOOL::default();
                event.IsSuccess(&mut success)?;
                if !success.as_bool() {
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    event.WebErrorStatus(&mut status)?;
                    if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                        *tab.error.lock().unwrap() =
                            Some("The browser could not load this page. Try reloading.".to_owned());
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0;
        core.add_NavigationCompleted(&handler, &mut token)
    })
    .await
}

pub(super) fn pick_folder(
    title: &str,
    start: Option<&std::path::Path>,
) -> Result<Option<std::path::PathBuf>> {
    use windows::{
        Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        Win32::UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileDialog,
            IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
        },
        core::HRESULT,
    };
    // IFileDialog is an STA COM object. Balance initialization after the
    // dialog and all of its shell items have been released.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|error| error.to_string())?;
        let result = (|| {
            let dialog: IFileDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
            )?;
            dialog.SetTitle(&HSTRING::from(title))?;
            if let Some(start) = start.filter(|path| path.is_dir())
                && let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                    &HSTRING::from(start.as_os_str()),
                    None,
                )
            {
                dialog.SetFolder(&folder)?;
            }
            if let Err(error) = dialog.Show(None) {
                if error.code() == HRESULT::from_win32(1223) {
                    return Ok(None);
                }
                return Err(error);
            }
            let folder = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            Ok(Some(std::path::PathBuf::from(webview2_com::take_pwstr(
                folder,
            ))))
        })();
        CoUninitialize();
        result.map_err(|error: windows::core::Error| error.to_string())
    }
}

pub(in crate::browser) async fn clear_site_data(view: &Webview, url: &tauri::Url) -> Result<()> {
    cdp(
        view,
        "Storage.clearDataForOrigin",
        json!({
            "origin": url.origin().ascii_serialization(), "storageTypes": "all"
        }),
    )
    .await?;
    Ok(())
}

/// Clears only cookies and site storage (preserving cache and browsing history).
pub(in crate::browser) async fn clear_all_cookies_and_site_data(view: &Webview) -> Result<()> {
    cdp(view, "Network.clearBrowserCookies", json!({})).await?;
    if let Ok(url) = view.url()
        && matches!(url.scheme(), "http" | "https")
    {
        let _ = cdp(
            view,
            "Storage.clearDataForOrigin",
            json!({
                "origin": url.origin().ascii_serialization(),
                "storageTypes": "cookies,local_storage,indexeddb,service_workers,websql"
            }),
        )
        .await;
    }
    Ok(())
}

/// Keep only the engine's visible security state and certificate summary.
/// The raw certificate chain has no role in the site information panel.
pub(in crate::browser) async fn watch_security(
    view: &Webview,
    tab: std::sync::Arc<super::super::Tab>,
) {
    use webview2_com::DevToolsProtocolEventReceivedEventHandler;
    let registered = native(view, move |core| unsafe {
        let receiver =
            core.GetDevToolsProtocolEventReceiver(w!("Security.visibleSecurityStateChanged"))?;
        let handler =
            DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |sender, args| {
                let (Some(sender), Some(args)) = (sender, args) else {
                    return Ok(());
                };
                let mut source = windows::core::PWSTR::null();
                sender.Source(&mut source)?;
                let Ok(url) = tauri::Url::parse(&webview2_com::take_pwstr(source)) else {
                    return Ok(());
                };
                let mut payload = windows::core::PWSTR::null();
                args.ParameterObjectAsJson(&mut payload)?;
                let Ok(data) = serde_json::from_str::<Value>(&webview2_com::take_pwstr(payload))
                else {
                    return Ok(());
                };
                let visible = &data["visibleSecurityState"];
                let certificate = &visible["certificateSecurityState"];
                *tab.security.lock().unwrap() = Some((
                    url.origin().ascii_serialization(),
                    json!({
                        "state": visible["securityState"],
                        "certificate": certificate.as_object().map(|_| json!({
                            "subject": certificate["subjectName"],
                            "issuer": certificate["issuer"],
                            "validTo": certificate["validTo"],
                            "protocol": certificate["protocol"],
                            "error": certificate["certificateNetworkError"],
                        })),
                    }),
                ));
                Ok(())
            }));
        let mut token = 0;
        receiver.add_DevToolsProtocolEventReceived(&handler, &mut token)
    })
    .await;
    if registered.is_ok() {
        let _ = cdp(view, "Security.enable", json!({})).await;
    }
}
