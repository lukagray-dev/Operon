//! Standalone zero-database WebSocket relay server (`operon-relay`) for cross-device
//! Remote Control (Operon Mobile <-> Desktop / VS Code).
//!
//! Usage:
//!   operon-relay [--listen 0.0.0.0:8787]
//!   PORT=8787 operon-relay

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod runner {
    use std::env;
    use std::io;
    use std::process;

    use operon_bridge::remote::relay::{DEFAULT_TOKENINFO_URL, run_relay_server};
    use tokio::net::TcpListener;
    use tracing_subscriber::EnvFilter;

    pub async fn run() {
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(io::stderr)
            .with_ansi(false)
            .try_init();

        let args: Vec<String> = env::args().skip(1).collect();
        let mut listen_addr = env::var("PORT")
            .ok()
            .map(|p| format!("0.0.0.0:{}", p.trim()))
            .unwrap_or_else(|| "0.0.0.0:8787".to_string());

        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--listen" | "-l" => {
                    if let Some(addr) = args.get(i + 1) {
                        listen_addr = addr.clone();
                        i += 2;
                        continue;
                    }
                    eprintln!("error: --listen requires an <ip:port> address");
                    process::exit(2);
                }
                "--help" | "-h" => {
                    println!(
                        "operon-relay\n\
                         Stateless zero-DB WebSocket relay for Operon Remote Control.\n\n\
                         USAGE:\n  operon-relay [--listen 0.0.0.0:8787]"
                    );
                    return;
                }
                unknown => {
                    eprintln!("error: unknown argument '{unknown}'");
                    process::exit(2);
                }
            }
        }

        let tokeninfo_url = env::var("OPERON_TOKENINFO_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_TOKENINFO_URL.to_string());

        let listener = match TcpListener::bind(&listen_addr).await {
            Ok(l) => l,
            Err(err) => {
                eprintln!("failed to bind relay on {listen_addr}: {err}");
                process::exit(1);
            }
        };

        tracing::info!("operon-relay listening on ws://{listen_addr}");
        run_relay_server(listener, tokeninfo_url).await;
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[tokio::main]
async fn main() {
    runner::run().await;
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn main() {}
