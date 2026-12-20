//! WKWebView adapter. Retained WebKit objects and the Objective-C completion
//! blocks are created on the main thread supplied by Tauri.

use super::{Result, receive};
use base64::{Engine, engine::general_purpose::STANDARD};
use block2::RcBlock;
use objc2::{AnyThread, runtime::AnyObject};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
use objc2_foundation::{NSDictionary, NSError, NSOperatingSystemVersion, NSProcessInfo, NSString};
use objc2_web_kit::{WKContentWorld, WKWebView};
use serde_json::{Value, json};
use std::cell::RefCell;
use tauri::Webview;

pub(in crate::browser) fn supports_persistent_profile() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 14,
        minorVersion: 0,
        patchVersion: 0,
    })
}

pub(in crate::browser) async fn state(view: &Webview) -> Result<Value> {
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        // Tauri gives a live WKWebView pointer for the duration of this closure.
        let engine = unsafe { &*platform.inner().cast::<WKWebView>() };
        let value = unsafe {
            json!({
                "url": engine.URL().and_then(|url| url.absoluteString()).map(|text| text.to_string()).unwrap_or_default(),
                "title": engine.title().map(|title| title.to_string()).unwrap_or_default(),
                "back": engine.canGoBack(),
                "forward": engine.canGoForward(),
                "loading": engine.isLoading(),
            })
        };
        let _ = send.send(Ok(value));
    }).map_err(|e| e.to_string())?;
    receive(response).await
}

pub(in crate::browser) async fn navigation(view: &Webview, action: &str) -> Result<()> {
    let action = action.to_owned();
    view.with_webview(move |platform| {
        let engine = unsafe { &*platform.inner().cast::<WKWebView>() };
        unsafe {
            match action.as_str() {
                "browser.back" => {
                    engine.goBack();
                }
                "browser.forward" => {
                    engine.goForward();
                }
                "browser.reload" => {
                    engine.reload();
                }
                "browser.stop" => engine.stopLoading(),
                _ => unreachable!("validated browser navigation action"),
            }
        }
    })
    .map_err(|e| e.to_string())
}

pub(in crate::browser) async fn eval(view: &Webview, script: &str) -> Result<Value> {
    let (send, response) = tokio::sync::oneshot::channel();
    let script = format!("JSON.stringify({script})");
    view.with_webview(move |platform| {
        let engine = unsafe { &*platform.inner().cast::<WKWebView>() };
        let send = RefCell::new(Some(send));
        let callback = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            let result = if let Some(error) = unsafe { error.as_ref() } {
                Err(error.localizedDescription().to_string())
            } else if let Some(value) = unsafe { value.cast::<NSString>().as_ref() } {
                serde_json::from_str(&value.to_string()).map_err(|e| e.to_string())
            } else {
                Ok(Value::Null)
            };
            if let Some(send) = send.borrow_mut().take() {
                let _ = send.send(result);
            }
        });
        // The wrapper returns a string on success. The named content world
        // keeps picker state outside the page's JavaScript global object.
        unsafe {
            let world = WKContentWorld::worldWithName(&NSString::from_str("operon-picker"));
            engine.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(&script),
                None,
                &world,
                Some(&callback),
            );
        }
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

pub(in crate::browser) async fn capture(view: &Webview) -> Result<String> {
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let engine = unsafe { &*platform.inner().cast::<WKWebView>() };
        let send = RefCell::new(Some(send));
        let callback = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
            let result = (|| {
                if let Some(error) = unsafe { error.as_ref() } {
                    return Err(error.localizedDescription().to_string());
                }
                let image = unsafe { image.as_ref() }.ok_or("WebKit did not capture an image.")?;
                let tiff = image
                    .TIFFRepresentation()
                    .ok_or("Could not read the captured image.")?;
                let bitmap = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &tiff)
                    .ok_or("Could not read the captured bitmap.")?;
                let png = unsafe {
                    bitmap.representationUsingType_properties(
                        NSBitmapImageFileType::PNG,
                        &NSDictionary::new(),
                    )
                }
                .ok_or("Could not encode the screenshot.")?;
                let bytes = unsafe { png.as_bytes_unchecked() };
                Ok(STANDARD.encode(bytes))
            })();
            if let Some(send) = send.borrow_mut().take() {
                let _ = send.send(result);
            }
        });
        unsafe {
            engine.takeSnapshotWithConfiguration_completionHandler(None, &callback);
        }
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

/// WKWebView owns its error page and navigation delegate. Retain that delegate
/// so Tauri continues to enforce URL policy and report navigation callbacks.
pub(in crate::browser) async fn watch_load_errors(
    _view: &Webview,
    _tab: std::sync::Arc<super::super::Tab>,
) -> Result<()> {
    Ok(())
}

pub(in crate::browser) async fn clear_site_data(view: &Webview, url: &tauri::Url) -> Result<()> {
    use objc2::MainThreadMarker;
    use objc2_foundation::NSArray;
    use objc2_web_kit::{WKWebsiteDataRecord, WKWebsiteDataStore};
    use std::ptr::NonNull;
    let host = url.host_str().ok_or("The site has no host.")?.to_owned();
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let Some(main) = MainThreadMarker::new() else {
            let _ = send.send(Err("The browser data store is unavailable.".into()));
            return;
        };
        let engine = unsafe { &*platform.inner().cast::<WKWebView>() };
        let store = unsafe { engine.configuration().websiteDataStore() };
        let types = unsafe { WKWebsiteDataStore::allWebsiteDataTypes(main) };
        let send = RefCell::new(Some(send));
        let callback = RcBlock::new({
            let (store, types) = (store.clone(), types.clone());
            move |records: NonNull<NSArray<WKWebsiteDataRecord>>| {
                let matches: Vec<_> = unsafe { records.as_ref() }
                    .iter()
                    .filter(|record| {
                        super::matches_site_record(
                            &host,
                            &unsafe { record.displayName() }.to_string(),
                        )
                    })
                    .collect();
                let Some(send) = send.borrow_mut().take() else {
                    return;
                };
                if matches.is_empty() {
                    let _ = send.send(Ok(()));
                    return;
                }
                let send = RefCell::new(Some(send));
                let completion = RcBlock::new(move || {
                    if let Some(send) = send.borrow_mut().take() {
                        let _ = send.send(Ok(()));
                    }
                });
                let records = NSArray::from_retained_slice(&matches);
                unsafe {
                    store.removeDataOfTypes_forDataRecords_completionHandler(
                        &types,
                        &records,
                        &completion,
                    );
                }
            }
        });
        unsafe {
            store.fetchDataRecordsOfTypes_completionHandler(&types, &callback);
        }
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}

/// Clears only cookies and site storage (excluding disk/memory caches).
pub(in crate::browser) async fn clear_all_cookies_and_site_data(view: &Webview) -> Result<()> {
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSDate, NSSet, NSString};
    use objc2_web_kit::WKWebsiteDataStore;
    let (send, response) = tokio::sync::oneshot::channel();
    view.with_webview(move |platform| {
        let Some(_main) = MainThreadMarker::new() else {
            let _ = send.send(Err("The browser data store is unavailable.".into()));
            return;
        };
        let engine = unsafe { &*platform.inner().cast::<WKWebView>() };
        let store = unsafe { engine.configuration().websiteDataStore() };
        let types = NSSet::from_slice(&[
            &*NSString::from_str("WKWebsiteDataTypeCookies"),
            &*NSString::from_str("WKWebsiteDataTypeLocalStorage"),
            &*NSString::from_str("WKWebsiteDataTypeSessionStorage"),
            &*NSString::from_str("WKWebsiteDataTypeIndexedDBDatabases"),
            &*NSString::from_str("WKWebsiteDataTypeWebSQLDatabases"),
            &*NSString::from_str("WKWebsiteDataTypeServiceWorkerRegistrations"),
        ]);
        let since = unsafe { NSDate::distantPast() };
        let send = RefCell::new(Some(send));
        let completion = RcBlock::new(move || {
            if let Some(send) = send.borrow_mut().take() {
                let _ = send.send(Ok(()));
            }
        });
        unsafe {
            store.removeDataOfTypes_modifiedSince_completionHandler(&types, &since, &completion);
        }
    })
    .map_err(|e| e.to_string())?;
    receive(response).await
}
