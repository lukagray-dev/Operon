//! Runs the Windows Share Sheet on the thread that owns the Operon window.

use tauri::Window;
use windows::{
    ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager},
    Foundation::TypedEventHandler,
    Storage::{IStorageItem, StorageFile},
    Win32::{Foundation::HWND, UI::Shell::IDataTransferManagerInterop},
    core::{AgileReference, HSTRING, Interface, factory},
};
use windows_collections::IIterable;

pub async fn share(
    window: Window,
    name: String,
    title: String,
    content: String,
) -> Result<bool, String> {
    // Each sharing request owns its file so a second window cannot overwrite it.
    let directory = std::env::temp_dir()
        .join("operon-share")
        .join(uuid::Uuid::new_v4().to_string());
    let path = directory.join(name);
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::write(&path, content)
        .await
        .map_err(|e| e.to_string())?;

    let item = {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        // Marshal the storage item before passing it to the window and share event threads.
        AgileReference::new(&file.cast::<IStorageItem>().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    };
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let owner = window.clone();
    window
        .run_on_main_thread(move || {
            let result = owner.hwnd().map_err(|e| e.to_string()).and_then(|hwnd| {
                show(HWND(hwnd.0), item, HSTRING::from(title)).map_err(|e| e.to_string())
            });
            let _ = sender.send(result);
        })
        .map_err(|e| e.to_string())?;
    receiver.await.map_err(|e| e.to_string())??;
    Ok(true)
}

fn show(
    hwnd: HWND,
    file: AgileReference<IStorageItem>,
    title: HSTRING,
) -> windows::core::Result<()> {
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    // SAFETY: This runs on the Tauri UI thread with its live, owning HWND.
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
    // The callback is registered on this window's manager until Windows requests data.
    // Replacing it on a retry also handles a Share Sheet dismissed before requesting data.
    thread_local! {
        static HANDLERS: std::cell::RefCell<std::collections::HashMap<isize, i64>> = Default::default();
    }
    let key = hwnd.0 as isize;
    if let Some(token) = HANDLERS.with(|handlers| handlers.borrow_mut().remove(&key)) {
        let _ = manager.RemoveDataRequested(token);
    }
    let token = manager.DataRequested(&TypedEventHandler::<
        DataTransferManager,
        DataRequestedEventArgs,
    >::new(move |sender, args| {
        if let Some(args) = args.as_ref() {
            let request = args.Request()?;
            let data = request.Data()?;
            data.Properties()?.SetTitle(&title)?;
            let files: IIterable<IStorageItem> = vec![Some(file.resolve()?)].into();
            data.SetStorageItemsReadOnly(&files)?;
        }
        if let Some(sender) = sender.as_ref()
            && let Some(token) = HANDLERS.with(|handlers| handlers.borrow_mut().remove(&key))
        {
            let _ = sender.RemoveDataRequested(token);
        }
        Ok(())
    }))?;
    HANDLERS.with(|handlers| handlers.borrow_mut().insert(key, token));
    // SAFETY: hwnd is the same live window used to acquire the manager above.
    if let Err(error) = unsafe { interop.ShowShareUIForWindow(hwnd) } {
        HANDLERS.with(|handlers| handlers.borrow_mut().remove(&key));
        let _ = manager.RemoveDataRequested(token);
        return Err(error);
    }
    Ok(())
}
