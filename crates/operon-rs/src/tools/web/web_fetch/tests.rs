//! Unit and mock-HTTP integration tests for `web_fetch` SSRF guards, redirects,
//! HTML-to-Markdown extraction (`htmd` + `scraper`), and truncation.

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::args::parse_args;
use super::error::WebFetchError;
use super::executor::{FetchOptions, execute_with_options, validate_fetch_target};
use super::output::format_fetched_page;

#[test]
fn validates_web_fetch_args_and_bounds() {
    let ok = parse_args(&json!({ "url": "https://example.com" })).unwrap();
    assert_eq!(ok.max_chars, 15_000);

    let bounded =
        parse_args(&json!({ "url": "https://example.com", "max_chars": 50_000 })).unwrap();
    assert_eq!(bounded.max_chars, 50_000);

    assert!(parse_args(&json!({ "url": "" })).is_err());
    assert!(parse_args(&json!({ "url": "https://example.com", "max_chars": 999 })).is_err());
    assert!(parse_args(&json!({ "url": "https://example.com", "max_chars": 50_001 })).is_err());
}

#[tokio::test]
async fn ssrf_guard_blocks_non_http_and_local_metadata_targets() {
    let strict = FetchOptions::default();

    for blocked in [
        "file:///etc/passwd",
        "ftp://example.com/file.txt",
        "javascript:alert(1)",
        "http://localhost:8080/admin",
        "http://sub.localhost/secret",
        "http://127.0.0.1:3000/",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]:8000/",
        "http://10.0.0.5/internal",
        "http://192.168.1.1/",
        "http://[fe80::1]/",
    ] {
        let res = validate_fetch_target(blocked, strict).await;
        assert!(
            matches!(res, Err(WebFetchError::InvalidOrBlockedUrl { .. })),
            "expected SSRF block for {blocked}, got {res:?}"
        );
    }

    let public = validate_fetch_target("https://1.1.1.1/dns-query", strict).await;
    assert!(public.is_ok());
}

#[tokio::test]
async fn extracts_clean_markdown_strips_boilerplate_and_truncates() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0_u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);

                if head.contains("GET /pdf") {
                    let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: 4\r\nConnection: close\r\n\r\n%PDF";
                    let _ = sock.write_all(resp.as_bytes()).await;
                    return;
                }

                if head.contains("GET /redirect-ssrf") {
                    let resp = "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp.as_bytes()).await;
                    return;
                }

                let padding = "Detail sentence for truncation verification. ".repeat(40);
                let html = format!(
                    r#"<!doctype html>
                    <html>
                      <head><title>Tauri IPC Guide</title><style>body{{color:red}}</style></head>
                      <body>
                        <nav><a href="/home">Ignore Nav</a></nav>
                        <script>window.evil = true;</script>
                        <main>
                          <h1>Inter-Process Communication</h1>
                          <p>Tauri uses <strong>asynchronous</strong> message passing.</p>
                          <ul><li>Fast IPC</li><li>Zero local TCP ports</li></ul>
                          <pre><code class="language-rust">fn ping() -> bool {{ true }}</code></pre>
                          <p>{padding}</p>
                        </main>
                        <footer>Copyright Example</footer>
                      </body>
                    </html>"#
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                    html.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let test_opts = FetchOptions {
        allow_loopback_for_tests: true,
    };

    // 1. Clean HTML -> Markdown extraction + truncation at `max_chars = 1000`.
    let args = parse_args(&json!({
        "url": format!("http://{addr}/article"),
        "max_chars": 1000
    }))
    .unwrap();
    let page = execute_with_options(&client, &args, test_opts)
        .await
        .expect("fetch article");
    assert_eq!(page.title, "Tauri IPC Guide");
    assert!(page.truncated);
    assert!(page.markdown.contains("# Inter-Process Communication"));
    assert!(page.markdown.contains("**asynchronous**"));
    assert!(page.markdown.contains("fn ping() -> bool"));
    assert!(!page.markdown.contains("Ignore Nav"));
    assert!(!page.markdown.contains("window.evil"));
    assert!(!page.markdown.contains("Copyright Example"));

    let formatted = format_fetched_page(Some(1), &page);
    assert!(formatted.starts_with("=== Fetched [1]: Tauri IPC Guide ("));

    // 2. Binary MIME rejection (`application/pdf`).
    let pdf_args = parse_args(&json!({ "url": format!("http://{addr}/pdf") })).unwrap();
    let pdf_err = execute_with_options(&client, &pdf_args, test_opts)
        .await
        .unwrap_err();
    assert!(matches!(
        pdf_err,
        WebFetchError::UnsupportedContentType { .. }
    ));

    // 3. Redirect to link-local metadata IP must still be blocked even with `allow_loopback_for_tests`.
    let redir_args = parse_args(&json!({ "url": format!("http://{addr}/redirect-ssrf") })).unwrap();
    let redir_err = execute_with_options(&client, &redir_args, test_opts)
        .await
        .unwrap_err();
    assert!(matches!(
        redir_err,
        WebFetchError::InvalidOrBlockedUrl { .. }
    ));
}
