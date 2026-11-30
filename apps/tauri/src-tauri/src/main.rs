//! Desktop executable entry point for Operon (Windows, macOS, Linux).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    operon_tauri_lib::run();
}
