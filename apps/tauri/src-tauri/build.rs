//! Register custom commands with Tauri's ACL so only the trusted app views can invoke them.

fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&["rpc_call", "browser_panel_action"]),
    ))
    .expect("build Tauri capability manifest");
}
