//! Tauri v2 application library shared across Desktop and Mobile targets.
//!
//! Exposes a single Tauri IPC command (`rpc_call`) to the shared static UI:
//! - On **Mobile** (`#[cfg(mobile)]`), routes directly through embedded `operon_bridge::RpcRouter`.
//! - On **Desktop** (`#[cfg(not(mobile))]`), forwards to the `operon` daemon over stdio.

#[cfg(not(mobile))]
mod daemon;

#[cfg(mobile)]
use operon_bridge::RpcRouter;
#[cfg(mobile)]
use tauri::State;

#[cfg(not(mobile))]
use daemon::DaemonBridge;
#[cfg(not(mobile))]
use tauri::State;

/// Mobile IPC command: invokes the embedded `RpcRouter` directly in-process.
#[cfg(mobile)]
#[tauri::command]
fn rpc_call(router: State<'_, RpcRouter>, payload: String) -> Result<String, String> {
    router
        .handle_json_str(&payload)
        .ok_or_else(|| "notification produced no JSON-RPC response".to_string())
}

/// Desktop IPC command: forwards JSON-RPC strings to the `operon` child daemon.
#[cfg(not(mobile))]
#[tauri::command]
fn rpc_call(bridge: State<'_, DaemonBridge>, payload: String) -> Result<String, String> {
    bridge.call(&payload)
}

/// Bootstraps the Tauri runtime for both Desktop and Mobile (`mobile_entry_point`).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(mobile)]
    let builder = builder.manage(RpcRouter::new());

    #[cfg(not(mobile))]
    let builder = builder.manage(DaemonBridge::new());

    builder
        .invoke_handler(tauri::generate_handler![rpc_call])
        .run(tauri::generate_context!())
        .expect("error while running Operon Tauri application");
}
