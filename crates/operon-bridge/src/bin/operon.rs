//! Headless async `operon` daemon binary.
//!
//! Speaks multiplexed JSON-RPC 2.0 over `stdin`/`stdout` in two framing modes:
//! - Default (`--stdio`): Newline-delimited JSON lines (Desktop & VS Code).
//! - `--native-messaging`: 4-byte little-endian length-prefixed JSON frames
//!   required by Chrome / Edge Native Messaging.
//!
//! Engineering invariants:
//! - All diagnostic `tracing` logs write strictly to `stderr` so `stdout` carries
//!   100% pure JSON-RPC 2.0 frames.
//! - Each incoming request spawns onto `tokio::spawn` (`JoinSet`) so long-running
//!   provider discovery or LLM turns never block fast RPCs or `storage.changed` pushes.

use std::env;
use std::io;
use std::process;
use std::sync::Arc;

use operon_bridge::host::event_pump::spawn_storage_event_pump_with_sync;
use operon_bridge::remote::host::spawn_remote_host_loop;
use operon_bridge::transport::{LineSink, MAX_NATIVE_MSG_BYTES, NativeMessagingSink, RpcSink};
use operon_bridge::{RpcRouter, spawn_periodic_drive_sync};
use operon_rs::config::schema::HostKind;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, BufReader};
use tokio::task::JoinSet;
use tracing_subscriber::EnvFilter;

/// Daemon version read from Cargo at compile time.
const DAEMON_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FramingMode {
    StdioLines,
    NativeMessaging,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DaemonCliOptions {
    mode: FramingMode,
    host_kind: HostKind,
}

fn parse_host_kind(raw: &str) -> Result<HostKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "desktop" => Ok(HostKind::Desktop),
        "vscode" => Ok(HostKind::VsCode),
        "chrome" => Ok(HostKind::Chrome),
        other => Err(format!(
            "invalid --host value '{other}': expected desktop, vscode, or chrome"
        )),
    }
}

fn parse_args(args: &[String]) -> Result<Option<DaemonCliOptions>, String> {
    let mut mode = FramingMode::StdioLines;
    let mut explicit_host: Option<HostKind> = None;
    let mut skip_next_hwnd = false;
    let mut expect_host_value = false;

    for arg in args {
        if skip_next_hwnd {
            // Consume the HWND value following `--parent-window <hwnd>` on Windows Chromium hosts.
            skip_next_hwnd = false;
            mode = FramingMode::NativeMessaging;
            continue;
        }
        if expect_host_value {
            expect_host_value = false;
            explicit_host = Some(parse_host_kind(arg)?);
            continue;
        }

        match arg.as_str() {
            "--stdio" => mode = FramingMode::StdioLines,
            "--native-messaging" => mode = FramingMode::NativeMessaging,
            "--host" => expect_host_value = true,
            host_arg if host_arg.starts_with("--host=") => {
                explicit_host = Some(parse_host_kind(&host_arg["--host=".len()..])?);
            }
            "--version" | "-V" => {
                println!("operon {DAEMON_VERSION}");
                return Ok(None);
            }
            "--help" | "-h" => {
                println!(
                    "operon {DAEMON_VERSION}\n\
                     Headless JSON-RPC 2.0 daemon for Operon.\n\n\
                     USAGE:\n  operon [--stdio | --native-messaging] [--host desktop|vscode|chrome]\n\n\
                     FLAGS:\n  --stdio             Newline-delimited JSON-RPC 2.0 (default)\n  \
                     --native-messaging  Chrome/Edge 4-byte LE length-prefixed framing\n  \
                     --host <kind>       Advertised Remote Control host identity\n  \
                     -V, --version       Print version\n  -h, --help          Print help"
                );
                return Ok(None);
            }
            // Chromium / Edge pass the calling extension origin (and on Windows, `--parent-window=<hwnd>`).
            origin
                if origin.starts_with("chrome-extension://")
                    || origin.starts_with("extension://") =>
            {
                mode = FramingMode::NativeMessaging;
            }
            parent_win if parent_win.starts_with("--parent-window=") => {
                mode = FramingMode::NativeMessaging;
            }
            "--parent-window" => {
                skip_next_hwnd = true;
                mode = FramingMode::NativeMessaging;
            }
            unknown => return Err(format!("unknown argument: {unknown}")),
        }
    }

    if skip_next_hwnd {
        return Err("missing value for --parent-window".to_string());
    }
    if expect_host_value {
        return Err("missing value for --host".to_string());
    }

    let host_kind = explicit_host.unwrap_or(match mode {
        FramingMode::StdioLines => HostKind::Desktop,
        FramingMode::NativeMessaging => HostKind::Chrome,
    });

    Ok(Some(DaemonCliOptions { mode, host_kind }))
}

/// Runs async multiplexed newline-delimited JSON-RPC 2.0 over `reader` and `sink`.
async fn run_stdio_loop<R>(router: &RpcRouter, reader: R, sink: Arc<dyn RpcSink>) -> io::Result<()>
where
    R: AsyncBufRead + Unpin,
{
    let mut lines = reader.lines();
    let mut in_flight: JoinSet<()> = JoinSet::new();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let payload = trimmed.to_string();
        let router_cloned = router.clone();
        let sink_cloned = Arc::clone(&sink);
        in_flight.spawn(async move {
            if let Some(reply) = router_cloned.handle_json_str(&payload).await
                && let Err(err) = sink_cloned.send_frame(&reply).await
            {
                tracing::debug!("failed to send stdio reply frame: {err}");
            }
        });
        while in_flight.try_join_next().is_some() {}
    }

    // Wait for all in-flight RPC tasks to flush their responses before exiting on EOF.
    while let Some(res) = in_flight.join_next().await {
        if let Err(err) = res {
            tracing::warn!("stdio RPC task panicked: {err}");
        }
    }

    Ok(())
}

/// Runs async Chrome Native Messaging (4-byte LE length prefix + UTF-8 JSON).
async fn run_native_messaging_loop<R>(
    router: &RpcRouter,
    mut reader: R,
    sink: Arc<dyn RpcSink>,
) -> io::Result<()>
where
    R: AsyncRead + Unpin,
{
    let mut len_buf = [0_u8; 4];
    let mut in_flight: JoinSet<()> = JoinSet::new();

    loop {
        match reader.read_exact(&mut len_buf).await {
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(err) => return Err(err),
        }

        let payload_len = u32::from_le_bytes(len_buf) as usize;
        if payload_len == 0 || payload_len > MAX_NATIVE_MSG_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid native message length: {payload_len}"),
            ));
        }

        let mut payload = vec![0_u8; payload_len];
        reader.read_exact(&mut payload).await?;

        let text = String::from_utf8(payload)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;

        let router_cloned = router.clone();
        let sink_cloned = Arc::clone(&sink);
        in_flight.spawn(async move {
            if let Some(reply) = router_cloned.handle_json_str(&text).await
                && let Err(err) = sink_cloned.send_frame(&reply).await
            {
                tracing::debug!("failed to send native-messaging reply frame: {err}");
            }
        });
        while in_flight.try_join_next().is_some() {}
    }

    while let Some(res) = in_flight.join_next().await {
        if let Err(err) = res {
            tracing::warn!("native-messaging RPC task panicked: {err}");
        }
    }

    Ok(())
}

fn init_stderr_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .with_ansi(false)
        .try_init();
}

async fn run_daemon<W: AsyncWrite + Unpin + Send + 'static>(
    opts: DaemonCliOptions,
    router: RpcRouter,
    stdout: W,
) -> io::Result<()> {
    let mode = opts.mode;
    let sink: Arc<dyn RpcSink> = match mode {
        FramingMode::StdioLines => Arc::new(LineSink::new(stdout)),
        FramingMode::NativeMessaging => Arc::new(NativeMessagingSink::new(stdout)),
    };
    router.set_sink(Arc::clone(&sink));
    router.state().set_host_kind(opts.host_kind);
    router
        .state()
        .set_native_messaging(mode == FramingMode::NativeMessaging);

    // Start the debounced `~/.operon/` watcher so edits from sibling surfaces push immediately.
    let (_watcher_guard, pump_handle) = match router.state().start_watcher() {
        Ok((watcher, rx)) => (
            Some(watcher),
            Some(spawn_storage_event_pump_with_sync(
                rx,
                Arc::clone(&sink),
                Arc::clone(router.state()),
            )),
        ),
        Err(err) => {
            tracing::warn!("filesystem watcher unavailable: {err}");
            (None, None)
        }
    };

    // Start background periodic Drive sync and (for Desktop/VS Code `--stdio`) outbound Remote Control host.
    let sync_handle = spawn_periodic_drive_sync(Arc::clone(router.state()));
    let inbound_handle = (mode == FramingMode::StdioLines
        && env::var("OPERON_ENABLE_INBOUND").as_deref() == Ok("1"))
    .then(|| tokio::spawn(operon_bridge::inbound::run(Arc::clone(router.state()))));
    let scheduler_handle = (mode == FramingMode::StdioLines
        && env::var("OPERON_ENABLE_SCHEDULER").as_deref() == Ok("1"))
    .then(|| {
        let state = router.state();
        let store = state.session_store.clone();
        let http = state.provider_http.clone();
        tokio::spawn(async move {
            if let Err(error) = operon_rs::cron::scheduler::run(store, http).await {
                tracing::warn!("Schedule worker unavailable: {error}");
            }
        })
    });
    // Start P2P WebRTC Remote Control host loop for Desktop, VS Code, AND Chrome!
    let remote_host_handle = spawn_remote_host_loop(router.clone(), opts.host_kind);

    let stdin = tokio::io::stdin();
    let result = match mode {
        FramingMode::StdioLines => {
            run_stdio_loop(&router, BufReader::new(stdin), Arc::clone(&sink)).await
        }
        FramingMode::NativeMessaging => {
            run_native_messaging_loop(&router, stdin, Arc::clone(&sink)).await
        }
    };

    if let Some(handle) = scheduler_handle {
        handle.abort();
        let _ = handle.await;
    }
    sync_handle.abort();
    if let Some(handle) = inbound_handle {
        handle.abort();
    }
    // Gracefully send `Bye` and flip Firebase RTDB presence `online: false` before exiting.
    remote_host_handle
        .shutdown(std::time::Duration::from_millis(1500))
        .await;
    if let Some(handle) = pump_handle {
        handle.abort();
    }

    result
}

#[tokio::main]
async fn main() {
    init_stderr_tracing();

    let args: Vec<String> = env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(Some(opts)) => opts,
        Ok(None) => return,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };

    let router = match RpcRouter::with_default_paths() {
        Ok(r) => r,
        Err(err) => {
            eprintln!("failed to initialize operon engine state: {err}");
            process::exit(1);
        }
    };

    if let Err(err) = run_daemon(opts, router, tokio::io::stdout()).await {
        eprintln!("operon daemon exited with I/O error: {err}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operon_rs::config::OperonPaths;
    use std::fs;
    use std::io::Cursor;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use ulid::Ulid;

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(label: &str) -> Self {
            Self(std::env::temp_dir().join(format!("operon-bin-{label}-{}", Ulid::new())))
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn stdio_loop_frames_json_lines_cleanly() {
        let tmp = TempRoot::new("stdio");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"system.ping","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"settings.get","params":{}}"#,
        ]
        .join("\n")
            + "\n";

        let shared_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let (writer, mut reader) = tokio::io::duplex(64 * 1024);
        let sink: Arc<dyn RpcSink> = Arc::new(LineSink::new(writer));

        let buf_copy = Arc::clone(&shared_buf);
        let drain = tokio::spawn(async move {
            let mut tmp_vec = Vec::new();
            let _ = reader.read_to_end(&mut tmp_vec).await;
            *buf_copy.lock().await = tmp_vec;
        });

        run_stdio_loop(&router, Cursor::new(input.into_bytes()), sink)
            .await
            .expect("stdio loop succeeds");
        drain.await.expect("drain");

        let bytes = shared_buf.lock().await;
        let text = String::from_utf8(bytes.clone()).expect("utf8");
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("\"jsonrpc\":\"2.0\""));
        assert!(text.contains("\"ok\":true"));
    }

    #[tokio::test]
    async fn native_messaging_loop_handles_4_byte_le_framing() {
        let tmp = TempRoot::new("native");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let msg = br#"{"jsonrpc":"2.0","id":7,"method":"system.ping","params":{}}"#;
        let len_prefix = (msg.len() as u32).to_le_bytes();

        let mut framed_input = Vec::new();
        framed_input.extend_from_slice(&len_prefix);
        framed_input.extend_from_slice(msg);

        let (writer, mut reader) = tokio::io::duplex(64 * 1024);
        let sink: Arc<dyn RpcSink> = Arc::new(NativeMessagingSink::new(writer));

        let read_task = tokio::spawn(async move {
            let mut out = Vec::new();
            let _ = reader.read_to_end(&mut out).await;
            out
        });

        run_native_messaging_loop(&router, Cursor::new(framed_input), sink)
            .await
            .expect("native messaging succeeds");

        let framed_output = read_task.await.expect("read task");
        assert!(framed_output.len() > 4);
        let out_len = u32::from_le_bytes(framed_output[0..4].try_into().unwrap()) as usize;
        assert_eq!(out_len, framed_output.len() - 4);
        let json_str = std::str::from_utf8(&framed_output[4..]).expect("utf8");
        assert!(json_str.contains("\"id\":7"));
        assert!(json_str.contains("\"ok\":true"));
    }

    #[test]
    fn chrome_extension_origin_arg_selects_native_messaging() {
        let args = vec!["chrome-extension://abcdefg/".to_string()];
        assert_eq!(
            parse_args(&args).unwrap(),
            Some(DaemonCliOptions {
                mode: FramingMode::NativeMessaging,
                host_kind: HostKind::Chrome,
            })
        );
    }

    #[test]
    fn windows_chrome_origin_and_parent_window_args_select_native_messaging() {
        let args = vec![
            "chrome-extension://kakafkhbjmimfkfccepjnoieaiopcmpk/".to_string(),
            "--parent-window=197254".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Some(DaemonCliOptions {
                mode: FramingMode::NativeMessaging,
                host_kind: HostKind::Chrome,
            })
        );

        let split_args = vec![
            "chrome-extension://kakafkhbjmimfkfccepjnoieaiopcmpk/".to_string(),
            "--parent-window".to_string(),
            "197254".to_string(),
        ];
        assert_eq!(
            parse_args(&split_args).unwrap(),
            Some(DaemonCliOptions {
                mode: FramingMode::NativeMessaging,
                host_kind: HostKind::Chrome,
            })
        );

        let vscode_args = vec![
            "--stdio".to_string(),
            "--host".to_string(),
            "vscode".to_string(),
        ];
        assert_eq!(
            parse_args(&vscode_args).unwrap(),
            Some(DaemonCliOptions {
                mode: FramingMode::StdioLines,
                host_kind: HostKind::VsCode,
            })
        );

        assert!(parse_args(&["--unknown-flag".to_string()]).is_err());
        assert!(parse_args(&["--parent-window".to_string()]).is_err());
        assert!(parse_args(&["--host".to_string()]).is_err());
        assert!(parse_args(&["--host=mobile".to_string()]).is_err());
    }
}
