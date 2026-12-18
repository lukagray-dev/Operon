//! Bounded loopback callback handling for MCP browser consent.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

pub(super) async fn receive(
    listener: &TcpListener,
    redirect: &str,
    state: &str,
) -> Result<(TcpStream, Url), String> {
    loop {
        let (mut socket, _) = listener
            .accept()
            .await
            .map_err(|_| "The MCP sign-in callback could not accept a connection.")?;
        let mut line = String::new();
        let read = tokio::time::timeout(
            Duration::from_secs(3),
            BufReader::new((&mut socket).take(8192)).read_line(&mut line),
        )
        .await;
        if !matches!(read, Ok(Ok(count)) if count > 0) || !line.ends_with('\n') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let target = match (parts.next(), parts.next()) {
            (Some("GET"), Some(target)) if target.starts_with("/callback?") => target,
            _ => continue,
        };
        let Some(query) = target.strip_prefix("/callback?") else {
            continue;
        };
        let Ok(url) = Url::parse(&format!("{redirect}?{query}")) else {
            continue;
        };
        let mut states = url.query_pairs().filter(|(key, _)| key == "state");
        if !states.next().is_some_and(|(_, value)| value == state) || states.next().is_some() {
            respond(&mut socket, false).await;
            continue;
        }
        if url.query_pairs().any(|(key, _)| key == "error") {
            respond(&mut socket, false).await;
            return Err("MCP authorization was cancelled or declined.".into());
        }
        let mut codes = url.query_pairs().filter(|(key, _)| key == "code");
        if !codes.next().is_some_and(|(_, value)| !value.is_empty())
            || codes.next().is_some()
            || url.query_pairs().filter(|(key, _)| key == "iss").count() > 1
        {
            respond(&mut socket, false).await;
            return Err("The OAuth provider returned an invalid callback.".into());
        }
        return Ok((socket, url));
    }
}

pub(super) async fn respond(socket: &mut TcpStream, success: bool) {
    let (status, message) = if success {
        (
            "200 OK",
            "Signed in. You can close this tab and return to Operon.",
        )
    } else {
        (
            "400 Bad Request",
            "Sign-in could not be completed. Return to Operon to retry.",
        )
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len(),
    );
    let _ = tokio::time::timeout(
        Duration::from_secs(2),
        socket.write_all(response.as_bytes()),
    )
    .await;
}
