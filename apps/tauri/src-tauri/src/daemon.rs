//! Desktop child-process bridge to the headless `operon` JSON-RPC 2.0 daemon.
//!
//! Spawns `operon --stdio` lazily on first RPC call and communicates over
//! newline-delimited JSON on `stdin`/`stdout` with zero open local ports.

use std::env;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

/// Holds the active `operon` child process pipes protected by a mutex so
/// concurrent Tauri command invocations serialize cleanly line-by-line.
pub struct DaemonProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl DaemonProcess {
    /// Spawns `operon --stdio` from the resolved executable path.
    pub fn spawn(binary_path: &Path) -> Result<Self, String> {
        let mut child = Command::new(binary_path)
            .arg("--stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| {
                format!(
                    "failed to spawn operon daemon at {}: {err}",
                    binary_path.display()
                )
            })?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "missing stdin pipe on operon daemon".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "missing stdout pipe on operon daemon".to_string())?;

        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    /// Sends one raw JSON-RPC 2.0 line and reads back the single-line response.
    pub fn send_line(&mut self, payload: &str) -> Result<String, String> {
        // Strip embedded newlines to preserve line-delimited JSON-RPC framing.
        let compact = payload.replace(['\r', '\n'], "");
        self.stdin
            .write_all(compact.as_bytes())
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush())
            .map_err(|err| format!("failed writing to operon daemon stdin: {err}"))?;

        let mut reply = String::new();
        let read = self
            .stdout
            .read_line(&mut reply)
            .map_err(|err| format!("failed reading from operon daemon stdout: {err}"))?;

        if read == 0 {
            return Err("operon daemon closed stdout unexpectedly".to_string());
        }

        Ok(reply.trim_end_matches(['\r', '\n']).to_string())
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Managed Tauri state wrapping an optional `DaemonProcess`.
#[derive(Default)]
pub struct DaemonBridge {
    process: Mutex<Option<DaemonProcess>>,
}

impl DaemonBridge {
    /// Creates an unstarted `DaemonBridge` (daemon spawns on first RPC call).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Locates the `operon` binary next to the current executable or on `PATH`.
    #[must_use]
    pub fn locate_binary() -> PathBuf {
        let bin_name = if cfg!(windows) {
            "operon.exe"
        } else {
            "operon"
        };

        if let Ok(exe) = env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let sibling = dir.join(bin_name);
            if sibling.is_file() {
                return sibling;
            }
        }

        PathBuf::from(bin_name)
    }

    /// Sends a raw JSON-RPC 2.0 request to the daemon, spawning or restarting it if needed.
    pub fn call(&self, payload: &str) -> Result<String, String> {
        let mut guard = self
            .process
            .lock()
            .map_err(|_| "daemon bridge lock poisoned".to_string())?;

        if guard.is_none() {
            let bin = Self::locate_binary();
            *guard = Some(DaemonProcess::spawn(&bin)?);
        }

        let proc_ref = guard.as_mut().expect("daemon initialized above");
        match proc_ref.send_line(payload) {
            Ok(reply) => Ok(reply),
            Err(first_err) => {
                // Drop dead child and retry once before surfacing failure.
                *guard = None;
                let bin = Self::locate_binary();
                let mut restarted = DaemonProcess::spawn(&bin)
                    .map_err(|spawn_err| format!("{first_err}; restart failed: {spawn_err}"))?;
                let reply = restarted.send_line(payload)?;
                *guard = Some(restarted);
                Ok(reply)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_binary_returns_platform_executable_name() {
        let bin = DaemonBridge::locate_binary();
        let name = bin.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if cfg!(windows) {
            assert_eq!(name, "operon.exe");
        } else {
            assert_eq!(name, "operon");
        }
    }

    #[test]
    fn daemon_process_handles_stdio_roundtrip_when_built() {
        let bin_name = if cfg!(windows) {
            "operon.exe"
        } else {
            "operon"
        };
        let candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("target")
            .join("debug")
            .join(bin_name);
        if !candidate.is_file() {
            return;
        }

        let mut proc = DaemonProcess::spawn(&candidate).expect("spawn operon daemon");
        let reply = proc
            .send_line(r#"{"jsonrpc":"2.0","id":1,"method":"test.ping","params":{}}"#)
            .expect("daemon reply");
        assert!(reply.contains("\"jsonrpc\":\"2.0\""));
        assert!(reply.contains("\"id\":1"));
    }
}
