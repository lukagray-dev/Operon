//! Owns one platform pseudoterminal, its writable stream, and its shell process.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use portable_pty::{Child, ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

type Reader = Box<dyn Read + Send>;
type ShellChild = Box<dyn Child + Send + Sync>;

pub(super) struct Pty {
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(windows)]
fn user_shell() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(windows).join("System32/WindowsPowerShell/v1.0/powershell.exe")
}

#[cfg(not(windows))]
fn user_shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file())
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

pub(super) fn size(cols: u16, rows: u16) -> Result<PtySize, String> {
    if !(1..=1000).contains(&cols) || !(1..=1000).contains(&rows) {
        return Err("Terminal dimensions must be between 1 and 1000".into());
    }
    Ok(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })
}

impl Pty {
    pub(super) fn spawn(
        cwd: &Path,
        dimensions: PtySize,
    ) -> Result<(Self, Reader, ShellChild, String), String> {
        let shell = user_shell();
        let shell_name = shell
            .file_name()
            .unwrap_or(shell.as_os_str())
            .to_string_lossy()
            .into_owned();
        let pair = native_pty_system()
            .openpty(dimensions)
            .map_err(|error| error.to_string())?;
        // Acquire both streams before starting a process so any setup error
        // leaves no running child behind.
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| error.to_string())?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|error| error.to_string())?;
        let mut command = CommandBuilder::new(shell);
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        #[cfg(windows)]
        command.arg("-NoLogo");
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| error.to_string())?;
        let killer = child.clone_killer();
        drop(pair.slave);
        Ok((
            Self {
                master: Mutex::new(Some(pair.master)),
                writer: Mutex::new(writer),
                killer: Mutex::new(killer),
            },
            reader,
            child,
            shell_name,
        ))
    }

    pub(super) fn write(&self, data: &str) -> Result<(), String> {
        let mut writer = lock(&self.writer);
        writer
            .write_all(data.as_bytes())
            .and_then(|()| writer.flush())
            .map_err(|error| error.to_string())
    }

    pub(super) fn resize(&self, dimensions: PtySize) -> Result<(), String> {
        let master = lock(&self.master);
        master
            .as_ref()
            .ok_or("The shell has exited")?
            .resize(dimensions)
            .map_err(|error| error.to_string())
    }

    pub(super) fn terminate(&self) {
        // The wait thread owns reaping, and the read thread drains final output
        // even on Windows where closing ConPTY may wait for its output pipe.
        let _ = lock(&self.killer).kill();
    }

    pub(super) fn release_master(&self) {
        drop(lock(&self.master).take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    // Exercise the actual platform PTY. The variable is set in one input
    // transaction and read in another, so one-shot shell execution cannot pass.
    #[test]
    fn shell_preserves_state_across_input_and_reports_exit() {
        let cwd = std::env::current_dir().unwrap();
        let (pty, mut reader, mut child, _) = Pty::spawn(&cwd, size(80, 24).unwrap()).unwrap();
        let (output_tx, output_rx) = mpsc::channel();
        let output = std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 || output_tx.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        let result = (|| -> Result<(), String> {
            pty.resize(size(100, 32)?)?;
            #[cfg(windows)]
            let (set, show) = (
                "$operonPtyTest = 'persist'\r",
                "Write-Output ('OPS-' + $operonPtyTest)\r",
            );
            #[cfg(not(windows))]
            let (set, show) = (
                "operon_pty_test=persist\r",
                "printf 'OPS-%s\\n' \"$operon_pty_test\"\r",
            );
            pty.write(set)?;
            pty.write(show)?;
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut received = Vec::new();
            loop {
                let bytes = output_rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .map_err(|error| {
                        format!(
                            "Missing shell output: {error}: {}",
                            String::from_utf8_lossy(&received)
                        )
                    })?;
                received.extend_from_slice(&bytes);
                if received
                    .windows(b"OPS-persist".len())
                    .any(|text| text == b"OPS-persist")
                {
                    break;
                }
            }
            pty.write("exit 7\r")?;
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                    return if status.exit_code() == 7 {
                        Ok(())
                    } else {
                        Err(format!("Unexpected exit: {status}"))
                    };
                }
                if Instant::now() >= deadline {
                    return Err("Shell did not exit".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })();
        if result.is_err() {
            pty.terminate();
            let _ = child.wait();
        }
        pty.release_master();
        output.join().unwrap();
        result.unwrap();
    }
}
