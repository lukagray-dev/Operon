//! Headless `operon` daemon binary.
//!
//! Speaks JSON-RPC 2.0 over `stdin`/`stdout` in two framing modes:
//! - Default (`--stdio`): Newline-delimited JSON lines (Desktop & VS Code).
//! - `--native-messaging`: 4-byte little-endian length-prefixed JSON frames
//!   required by Chrome / Edge Native Messaging.

use std::env;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process;

use operon_bridge::RpcRouter;

/// Daemon version read from Cargo at compile time.
const DAEMON_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Maximum Chrome Native Messaging payload size (1 MiB per Chromium host spec).
const MAX_NATIVE_MSG_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FramingMode {
    StdioLines,
    NativeMessaging,
}

fn parse_args(args: &[String]) -> Result<Option<FramingMode>, String> {
    let mut mode = FramingMode::StdioLines;
    for arg in args {
        match arg.as_str() {
            "--stdio" => mode = FramingMode::StdioLines,
            "--native-messaging" => mode = FramingMode::NativeMessaging,
            "--version" | "-V" => {
                println!("operon {DAEMON_VERSION}");
                return Ok(None);
            }
            "--help" | "-h" => {
                println!(
                    "operon {DAEMON_VERSION}\n\
                     Headless JSON-RPC 2.0 daemon for Operon.\n\n\
                     USAGE:\n  operon [--stdio | --native-messaging]\n\n\
                     FLAGS:\n  --stdio             Newline-delimited JSON-RPC 2.0 (default)\n  \
                     --native-messaging  Chrome/Edge 4-byte LE length-prefixed framing\n  \
                     -V, --version       Print version\n  -h, --help          Print help"
                );
                return Ok(None);
            }
            // Chrome passes the calling extension origin as an argv argument.
            origin if origin.starts_with("chrome-extension://") => {
                mode = FramingMode::NativeMessaging;
            }
            unknown => return Err(format!("unknown argument: {unknown}")),
        }
    }
    Ok(Some(mode))
}

/// Runs newline-delimited JSON-RPC 2.0 over arbitrary buffered reader & writer.
fn run_stdio_loop<R: BufRead, W: Write>(
    router: &RpcRouter,
    mut reader: R,
    mut writer: W,
) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = reader.read_line(&mut line)?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = router.handle_json_str(trimmed) {
            writer.write_all(reply.as_bytes())?;
            writer.write_all(b"\n")?;
            writer.flush()?;
        }
    }
    Ok(())
}

/// Runs Chrome Native Messaging (4-byte little-endian length prefix + UTF-8 JSON).
fn run_native_messaging_loop<R: Read, W: Write>(
    router: &RpcRouter,
    mut reader: R,
    mut writer: W,
) -> io::Result<()> {
    let mut len_buf = [0_u8; 4];
    loop {
        match reader.read_exact(&mut len_buf) {
            Ok(()) => {}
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
        reader.read_exact(&mut payload)?;

        let text = String::from_utf8(payload)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;

        if let Some(reply) = router.handle_json_str(&text) {
            let reply_bytes = reply.as_bytes();
            let reply_len = u32::try_from(reply_bytes.len()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "response exceeds 4 GiB")
            })?;
            writer.write_all(&reply_len.to_le_bytes())?;
            writer.write_all(reply_bytes)?;
            writer.flush()?;
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mode = match parse_args(&args) {
        Ok(Some(mode)) => mode,
        Ok(None) => return,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };

    let router = RpcRouter::new();
    let stdin = io::stdin();
    let stdout = io::stdout();

    let result = match mode {
        FramingMode::StdioLines => {
            run_stdio_loop(&router, BufReader::new(stdin.lock()), stdout.lock())
        }
        FramingMode::NativeMessaging => {
            run_native_messaging_loop(&router, stdin.lock(), stdout.lock())
        }
    };

    if let Err(err) = result {
        eprintln!("operon daemon exited with I/O error: {err}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn stdio_loop_frames_json_lines_cleanly() {
        let router = RpcRouter::new();
        let input = r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":{}}"#;
        let mut output = Vec::new();
        run_stdio_loop(
            &router,
            Cursor::new(format!("{input}\n").as_bytes()),
            &mut output,
        )
        .expect("stdio loop succeeds");

        let text = String::from_utf8(output).expect("utf8");
        assert_eq!(text.lines().count(), 1);
        assert!(text.contains("\"jsonrpc\":\"2.0\""));
    }

    #[test]
    fn native_messaging_loop_handles_4_byte_le_framing() {
        let router = RpcRouter::new();
        let msg = br#"{"jsonrpc":"2.0","id":7,"method":"ping","params":{}}"#;
        let len_prefix = (msg.len() as u32).to_le_bytes();

        let mut framed_input = Vec::new();
        framed_input.extend_from_slice(&len_prefix);
        framed_input.extend_from_slice(msg);

        let mut framed_output = Vec::new();
        run_native_messaging_loop(&router, Cursor::new(framed_input), &mut framed_output)
            .expect("native messaging succeeds");

        assert!(framed_output.len() > 4);
        let out_len = u32::from_le_bytes(framed_output[0..4].try_into().unwrap()) as usize;
        assert_eq!(out_len, framed_output.len() - 4);
        let json_str = std::str::from_utf8(&framed_output[4..]).expect("utf8");
        assert!(json_str.contains("\"id\":7"));
    }

    #[test]
    fn chrome_extension_origin_arg_selects_native_messaging() {
        let args = vec!["chrome-extension://abcdefg/".to_string()];
        assert_eq!(
            parse_args(&args).unwrap(),
            Some(FramingMode::NativeMessaging)
        );
    }
}
