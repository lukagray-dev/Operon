//! Desktop-only terminal RPCs. Each window owns its shells and receives their
//! output through the same notification transport as its conversation UI.

mod pty;

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Emitter, Manager, Window};

use pty::{Pty, lock, size};

const MAX_TERMINALS_PER_WINDOW: usize = 16;
const MAX_INPUT_BYTES: usize = 64 * 1024;
type TerminalKey = (String, String);
type Processes = Mutex<HashMap<TerminalKey, Arc<Pty>>>;

#[derive(Clone, Default)]
pub(crate) struct Terminals(Arc<Processes>);

#[derive(Deserialize)]
struct Spawn {
    terminal_id: String,
    workspace_dir: Option<PathBuf>,
    cols: u16,
    rows: u16,
}

#[derive(Deserialize)]
struct WriteInput {
    terminal_id: String,
    data: String,
}

#[derive(Deserialize)]
struct Resize {
    terminal_id: String,
    cols: u16,
    rows: u16,
}

#[derive(Deserialize)]
struct Target {
    terminal_id: String,
}

fn parse<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

impl Terminals {
    /// A terminal can block while creating a shell or writing to its input pipe.
    /// The caller runs this handler off the async IPC worker.
    pub(crate) fn dispatch(
        &self,
        window: Window,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let label = window.label().to_owned();
        match method {
            "terminal.spawn" => self.spawn(window, parse(params)?),
            "terminal.write" => {
                let request: WriteInput = parse(params)?;
                if request.data.len() > MAX_INPUT_BYTES {
                    return Err("Terminal input chunk is too large".into());
                }
                self.find(label, request.terminal_id)?
                    .write(&request.data)?;
                Ok(json!({"ok": true}))
            }
            "terminal.resize" => {
                let request: Resize = parse(params)?;
                self.find(label, request.terminal_id)?
                    .resize(size(request.cols, request.rows)?)?;
                Ok(json!({"ok": true}))
            }
            "terminal.close" => {
                let target: Target = parse(params)?;
                let process = lock(&self.0).remove(&(label, target.terminal_id));
                if let Some(process) = process {
                    process.terminate();
                }
                Ok(json!({"ok": true}))
            }
            _ => Err("Unknown terminal method".into()),
        }
    }

    fn find(&self, label: String, id: String) -> Result<Arc<Pty>, String> {
        lock(&self.0)
            .get(&(label, id))
            .cloned()
            .ok_or_else(|| "The terminal is closed".into())
    }

    fn spawn(&self, window: Window, request: Spawn) -> Result<Value, String> {
        if request.terminal_id.is_empty()
            || request.terminal_id.len() > 80
            || !request
                .terminal_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Err("Invalid terminal ID".into());
        }
        let key = (window.label().to_owned(), request.terminal_id);
        let cwd = match request.workspace_dir {
            Some(path) if path.is_absolute() => path,
            Some(path) => {
                let expanded = operon_rs::config::OperonPaths::resolve_default()
                    .and_then(|paths| paths.expand_tilde(&path.to_string_lossy()))
                    .map_err(|error| error.to_string())?;
                if !expanded.is_absolute() {
                    return Err("Choose an absolute workspace directory for the terminal".into());
                }
                expanded
            }
            None => window
                .path()
                .home_dir()
                .map_err(|error| error.to_string())?,
        };
        let cwd = std::fs::canonicalize(&cwd)
            .map(operon_rs::policy::strip_windows_verbatim_prefix)
            .map_err(|error| format!("Cannot open terminal in {}: {error}", cwd.display()))?;
        if !cwd.is_dir() {
            return Err("The terminal workspace is not a directory".into());
        }
        let mut terminals = lock(&self.0);
        if window.app_handle().get_window(&key.0).is_none() {
            return Err("The terminal window is closed".into());
        }
        if terminals.contains_key(&key) {
            return Err("A terminal with this ID is already open".into());
        }
        if terminals
            .keys()
            .filter(|(owner, _)| owner == &key.0)
            .count()
            >= MAX_TERMINALS_PER_WINDOW
        {
            return Err("Close an existing terminal before opening another".into());
        }
        let (process, mut reader, mut child, shell) =
            Pty::spawn(&cwd, size(request.cols, request.rows)?)?;
        let process = Arc::new(process);
        terminals.insert(key.clone(), process.clone());
        drop(terminals);

        // Base64 preserves UTF-8 characters split across pipe reads. xterm
        // handles byte decoding, ANSI sequences and terminal replies itself.
        let output_window = window.clone();
        let output_id = key.1.clone();
        let output = std::thread::spawn(move || {
            let mut buffer = [0; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => emit(
                        &output_window,
                        "terminal.output",
                        json!({
                            "terminal_id": output_id, "data_base64": STANDARD.encode(&buffer[..count])
                        }),
                    ),
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });
        let registry = Arc::downgrade(&self.0);
        let result_id = key.1.clone();
        std::thread::spawn(move || {
            let exit_code = child.wait().ok().map(|status| status.exit_code());
            process.release_master();
            let _ = output.join();
            if let Some(registry) = registry.upgrade() {
                let mut terminals = lock(&registry);
                if terminals
                    .get(&key)
                    .is_some_and(|entry| Arc::ptr_eq(entry, &process))
                {
                    terminals.remove(&key);
                }
            }
            emit(
                &window,
                "terminal.exit",
                json!({"terminal_id": key.1, "exit_code": exit_code}),
            );
        });
        Ok(json!({"terminal_id": result_id, "shell": shell, "cwd": cwd}))
    }

    pub(crate) fn close_window(&self, label: &str) {
        let processes = {
            let mut all = lock(&self.0);
            let keys: Vec<_> = all
                .keys()
                .filter(|(owner, _)| owner == label)
                .cloned()
                .collect();
            keys.into_iter()
                .filter_map(|key| all.remove(&key))
                .collect::<Vec<_>>()
        };
        for process in processes {
            process.terminate();
        }
    }

    pub(crate) fn close_all(&self) {
        let all = std::mem::take(&mut *lock(&self.0));
        for process in all.into_values() {
            process.terminate();
        }
    }
}

fn emit(window: &Window, method: &str, params: Value) {
    let frame = json!({"jsonrpc": "2.0", "method": method, "params": params});
    let _ = window.emit_to(window.label(), "operon:rpc", frame.to_string());
    if let Some(bridge) = window.try_state::<crate::daemon::DaemonBridge>() {
        bridge.emit_host_event(method, params);
    }
}
