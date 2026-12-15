//! Unit and mock-HTTP integration tests for `web_search`.

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::args::parse_args;
use super::executor::{
    execute_with_endpoints, parse_duckduckgo_html, parse_duckduckgo_lite_html,
    unwrap_duckduckgo_url,
};
use super::output::{SearchResultItem, format_search_results};

#[test]
fn validates_args_and_bounds_deterministically() {
    let default_ok = parse_args(&json!({ "query": "  Tauri v2 Android IPC  " })).unwrap();
    assert_eq!(default_ok.query, "Tauri v2 Android IPC");
    assert_eq!(default_ok.max_results, 8);

    let custom_ok = parse_args(&json!({ "query": "rust", "max_results": 15 })).unwrap();
    assert_eq!(custom_ok.max_results, 15);

    assert!(parse_args(&json!({ "query": "   " })).is_err());
    assert!(parse_args(&json!({ "query": "rust", "max_results": 0 })).is_err());
    assert!(parse_args(&json!({ "query": "rust", "max_results": 16 })).is_err());
    assert!(parse_args(&json!("not-an-object")).is_err());
}

#[test]
fn unwraps_duckduckgo_redirects_and_filters_ads() {
    assert_eq!(
        unwrap_duckduckgo_url(
            "//duckduckgo.com/l/?uddg=https%3A%2F%2Fv2.tauri.app%2Fconcept%2Fipc%2F&rut=abc"
        )
        .as_deref(),
        Some("https://v2.tauri.app/concept/ipc/")
    );
    assert_eq!(
        unwrap_duckduckgo_url("https://duckduckgo.com/y.js?ad_domain=spam.example"),
        None
    );
    assert_eq!(unwrap_duckduckgo_url("javascript:alert(1)"), None);
}

#[test]
fn parses_duckduckgo_html_and_lite_markup_and_formats_empty_results() {
    let html = r#"
    <html><body>
      <div class="result result--ad">
        <a class="result__a" href="https://duckduckgo.com/y.js?ad=1">Sponsored Ad</a>
      </div>
      <div class="result results_links web-result">
        <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fv2.tauri.app%2F">Tauri &amp; Rust Docs</a>
        <a class="result__snippet">Build small, fast binaries with <b>Tauri v2</b>.</a>
      </div>
      <div class="result results_links web-result">
        <a class="result__a" href="https://doc.rust-lang.org/book/">The Rust Book</a>
        <a class="result__snippet">Official Rust programming language guide.</a>
      </div>
    </body></html>
    "#;

    let items = parse_duckduckgo_html(html, 8);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "Tauri & Rust Docs");
    assert_eq!(items[0].url, "https://v2.tauri.app/");
    assert_eq!(
        items[0].snippet,
        "Build small, fast binaries with Tauri v2."
    );

    let lite_html = r#"
    <html><body><table>
      <tr><td><a class="result-link" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Ftokio.rs%2F">Tokio Runtime</a></td></tr>
      <tr><td class="result-snippet">Asynchronous Rust runtime.</td></tr>
    </table></body></html>
    "#;
    let lite_items = parse_duckduckgo_lite_html(lite_html, 5);
    assert_eq!(lite_items.len(), 1);
    assert_eq!(lite_items[0].url, "https://tokio.rs/");

    let empty_banner = format_search_results("obscure query", &[]);
    assert!(empty_banner.contains("=== Web Search: \"obscure query\" (0 results) ==="));
    assert!(!empty_banner.trim().is_empty());

    let single = SearchResultItem {
        title: "One".into(),
        url: "https://one.example".into(),
        snippet: "First".into(),
    };
    let single_banner = format_search_results("one", &[(1, &single)]);
    assert!(single_banner.contains("(1 result) ==="));
    assert!(single_banner.contains("[1] One\nURL: https://one.example\nSnippet: First"));
}

#[tokio::test]
async fn falls_back_to_lite_endpoint_when_primary_is_rate_limited() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0_u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let (status, body) = if head.contains("GET /html") {
                    (
                        "202 Accepted",
                        r#"<html><body><div class="anomaly-modal">Challenge</div></body></html>"#,
                    )
                } else {
                    (
                        "200 OK",
                        r#"<html><body><table>
                          <tr><td><a class="result-link" href="https://example.org/guide">Lite Fallback Guide</a></td></tr>
                          <tr><td class="result-snippet">Served cleanly from Lite endpoint.</td></tr>
                        </table></body></html>"#,
                    )
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let client = reqwest::Client::new();
    let args = parse_args(&json!({ "query": "fallback test", "max_results": 4 })).unwrap();
    let results = execute_with_endpoints(
        &client,
        &args,
        &format!("http://{addr}/html"),
        &format!("http://{addr}/lite"),
    )
    .await
    .expect("fallback succeeds");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "Lite Fallback Guide");
    assert_eq!(results[0].url, "https://example.org/guide");
}
