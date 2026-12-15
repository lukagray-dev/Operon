//! SSRF-guarded HTTP(S) webpage fetcher and HTML-to-Markdown extractor (`htmd` + `scraper`).
//!
//! What this file does:
//! - Validates target URLs against an SSRF guard before connecting AND across every
//!   HTTP redirect hop (`http://` and `https://` only; blocks `localhost`, `127.0.0.0/8`,
//!   `169.254.0.0/16`, `::1`, link-local, ULA, and RFC1918 private networks).
//! - Streams up to 2 MiB of textual content, rejecting binary MIME types cleanly.
//! - Extracts `<title>` via `scraper` and converts HTML to clean Markdown via `htmd`
//!   (stripping `<script>`, `<style>`, `<nav>`, `<header>`, `<footer>`, `<aside>`, `<svg>`).
//! - Truncates output deterministically to `args.max_chars`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use futures_util::StreamExt;
use htmd::HtmlToMarkdown;
use reqwest::header::{CONTENT_TYPE, LOCATION};
use scraper::{Html, Selector};
use url::Url;

use super::args::WebFetchArgs;
use super::error::WebFetchError;
use super::output::FetchedWebPage;

const MAX_REDIRECT_HOPS: usize = 5;
const MAX_FETCH_BODY_BYTES: usize = 2 * 1024 * 1024;
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Internal options allowing loopback targets strictly inside `#[cfg(test)]` local mocks.
#[derive(Debug, Clone, Copy, Default)]
pub struct FetchOptions {
    /// When `true` (tests only), permits `127.0.0.1` / `::1` mock HTTP servers while
    /// still blocking `file://` and `169.254.0.0/16`.
    pub allow_loopback_for_tests: bool,
}

/// Fetches and extracts clean Markdown from `args.url` with full SSRF protection.
pub async fn execute(
    _shared_client: &reqwest::Client,
    args: &WebFetchArgs,
) -> std::result::Result<FetchedWebPage, WebFetchError> {
    let no_redirect_client = crate::providers::discovery::reqwest_client_builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| WebFetchError::HttpError {
            url: args.url.clone(),
            status: None,
            reason: format!("Failed to construct HTTP client: {e}"),
        })?;

    execute_with_options(&no_redirect_client, args, FetchOptions::default()).await
}

/// Executes `web_fetch` with explicit [`FetchOptions`] and manual redirect validation.
pub async fn execute_with_options(
    no_redirect_client: &reqwest::Client,
    args: &WebFetchArgs,
    opts: FetchOptions,
) -> std::result::Result<FetchedWebPage, WebFetchError> {
    let mut current_url = validate_fetch_target(&args.url, opts).await?;

    let mut final_response = None;
    for hop in 0..=MAX_REDIRECT_HOPS {
        let resp = no_redirect_client
            .get(current_url.clone())
            .header("User-Agent", BROWSER_USER_AGENT)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,text/markdown,text/plain,application/json;q=0.9,*/*;q=0.5",
            )
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await
            .map_err(|e| WebFetchError::HttpError {
                url: current_url.to_string(),
                status: None,
                reason: format!("HTTP request failed: {e}"),
            })?;

        let status = resp.status();
        if status.is_redirection() {
            if hop >= MAX_REDIRECT_HOPS {
                return Err(WebFetchError::HttpError {
                    url: current_url.to_string(),
                    status: Some(status.as_u16()),
                    reason: format!("Exceeded maximum redirect hops ({MAX_REDIRECT_HOPS})."),
                });
            }
            let Some(loc_val) = resp.headers().get(LOCATION) else {
                return Err(WebFetchError::HttpError {
                    url: current_url.to_string(),
                    status: Some(status.as_u16()),
                    reason: "Redirect response omitted Location header.".to_string(),
                });
            };
            let loc_str = loc_val
                .to_str()
                .map_err(|_| WebFetchError::InvalidOrBlockedUrl {
                    url: current_url.to_string(),
                    reason: "Redirect Location header is not valid UTF-8.".to_string(),
                })?;
            let next_raw =
                current_url
                    .join(loc_str)
                    .map_err(|e| WebFetchError::InvalidOrBlockedUrl {
                        url: loc_str.to_string(),
                        reason: format!("Invalid redirect URL: {e}"),
                    })?;
            // Re-validate every redirect hop against the SSRF guard before connecting!
            current_url = validate_fetch_target(next_raw.as_str(), opts).await?;
            continue;
        }

        if !status.is_success() {
            return Err(WebFetchError::HttpError {
                url: current_url.to_string(),
                status: Some(status.as_u16()),
                reason: format!("Server returned HTTP status {}.", status.as_u16()),
            });
        }

        final_response = Some(resp);
        break;
    }

    let resp = final_response.ok_or_else(|| WebFetchError::HttpError {
        url: current_url.to_string(),
        status: None,
        reason: "No response received after redirect resolution.".to_string(),
    })?;

    let content_type = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/html")
        .split(';')
        .next()
        .unwrap_or("text/html")
        .trim()
        .to_ascii_lowercase();

    if !is_supported_text_mime(&content_type) {
        return Err(WebFetchError::UnsupportedContentType {
            url: current_url.to_string(),
            content_type,
        });
    }

    // Stream body up to `MAX_FETCH_BODY_BYTES` so oversized documents never exhaust memory.
    let mut raw_bytes: Vec<u8> = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| WebFetchError::HttpError {
            url: current_url.to_string(),
            status: None,
            reason: format!("Failed while reading response stream: {e}"),
        })?;
        let remaining = MAX_FETCH_BODY_BYTES.saturating_sub(raw_bytes.len());
        if remaining == 0 {
            break;
        }
        if chunk.len() > remaining {
            raw_bytes.extend_from_slice(&chunk[..remaining]);
            break;
        }
        raw_bytes.extend_from_slice(&chunk);
    }

    let body_text = String::from_utf8_lossy(&raw_bytes).into_owned();
    let is_html = content_type == "text/html"
        || content_type == "application/xhtml+xml"
        || (content_type.is_empty() && body_text.trim_start().starts_with('<'));

    let (title, raw_markdown) = if is_html {
        extract_title_and_markdown(&body_text, &current_url)
    } else {
        let fallback_title = current_url
            .host_str()
            .unwrap_or_else(|| current_url.as_str())
            .to_string();
        (fallback_title, body_text.trim().to_string())
    };

    let snippet = build_snippet(&raw_markdown);
    let original_chars = raw_markdown.chars().count();
    let (markdown, truncated) = truncate_markdown(&raw_markdown, args.max_chars, original_chars);

    Ok(FetchedWebPage {
        final_url: current_url.to_string(),
        title,
        snippet,
        markdown,
        truncated,
        original_chars,
    })
}

/// Validates that `raw_url` uses `http://` or `https://` and does not resolve to
/// loopback, link-local, or private network addresses.
pub async fn validate_fetch_target(
    raw_url: &str,
    opts: FetchOptions,
) -> std::result::Result<Url, WebFetchError> {
    let parsed = Url::parse(raw_url.trim()).map_err(|e| WebFetchError::InvalidOrBlockedUrl {
        url: raw_url.to_string(),
        reason: format!("Malformed URL: {e}"),
    })?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(WebFetchError::InvalidOrBlockedUrl {
            url: raw_url.to_string(),
            reason: format!(
                "Disallowed URL scheme '{}': only http:// and https:// are permitted.",
                parsed.scheme()
            ),
        });
    }

    let Some(host) = parsed.host_str() else {
        return Err(WebFetchError::InvalidOrBlockedUrl {
            url: raw_url.to_string(),
            reason: "URL must include a valid hostname.".to_string(),
        });
    };

    let host_lower = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if !opts.allow_loopback_for_tests
        && (host_lower == "localhost"
            || host_lower.ends_with(".localhost")
            || host_lower == "ip6-localhost")
    {
        return Err(WebFetchError::InvalidOrBlockedUrl {
            url: raw_url.to_string(),
            reason: format!("Blocked SSRF target hostname '{host}'."),
        });
    }

    if let Ok(ip) = host_lower.parse::<IpAddr>() {
        if is_blocked_ip(ip, opts) {
            return Err(WebFetchError::InvalidOrBlockedUrl {
                url: raw_url.to_string(),
                reason: format!("Blocked SSRF IP address '{ip}'."),
            });
        }
        return Ok(parsed);
    }

    // Resolve DNS and inspect all returned IPs to defend against DNS rebinding / internal aliases.
    let port = parsed.port_or_known_default().unwrap_or(80);
    if let Ok(addrs) = tokio::net::lookup_host((host_lower.as_str(), port)).await {
        for addr in addrs {
            if is_blocked_ip(addr.ip(), opts) {
                return Err(WebFetchError::InvalidOrBlockedUrl {
                    url: raw_url.to_string(),
                    reason: format!(
                        "Hostname '{host}' resolved to disallowed internal/loopback IP '{}'.",
                        addr.ip()
                    ),
                });
            }
        }
    }

    Ok(parsed)
}

fn is_blocked_ip(ip: IpAddr, opts: FetchOptions) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4, opts),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ipv4(mapped, opts);
            }
            if v6.is_loopback() {
                return !opts.allow_loopback_for_tests;
            }
            is_blocked_ipv6_non_loopback(v6)
        }
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr, opts: FetchOptions) -> bool {
    if v4.is_loopback() {
        return !opts.allow_loopback_for_tests;
    }
    let octets = v4.octets();
    v4.is_link_local() // 169.254.0.0/16 (includes cloud metadata 169.254.169.254)
        || v4.is_private() // 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16
        || v4.is_unspecified() // 0.0.0.0
        || v4.is_broadcast()
        || v4.is_multicast()
        || (octets[0] == 100 && (octets[1] & 0b1100_0000) == 64) // 100.64.0.0/10 CGNAT
}

fn is_blocked_ipv6_non_loopback(v6: Ipv6Addr) -> bool {
    let segs = v6.segments();
    v6.is_unspecified()
        || v6.is_multicast()
        || (segs[0] & 0xfe00) == 0xfc00 // fc00::/7 Unique Local Address
        || (segs[0] & 0xffc0) == 0xfe80 // fe80::/10 Link-Local
}

fn is_supported_text_mime(mime: &str) -> bool {
    mime.is_empty()
        || mime.starts_with("text/")
        || mime == "application/xhtml+xml"
        || mime == "application/json"
        || mime == "application/ld+json"
        || mime == "application/xml"
        || mime == "application/javascript"
}

/// Extracts `<title>` via `scraper` and converts HTML to clean Markdown via `htmd`.
#[must_use]
pub fn extract_title_and_markdown(html: &str, url: &Url) -> (String, String) {
    let doc = Html::parse_document(html);
    let title_sel = Selector::parse("title").expect("valid title selector");
    let raw_title = doc
        .select(&title_sel)
        .next()
        .map(|el| el.text().collect::<Vec<_>>().join(" "))
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            url.host_str()
                .map(|h| h.to_string())
                .unwrap_or_else(|| url.to_string())
        });

    let converter = HtmlToMarkdown::builder()
        .skip_tags(vec![
            "script", "style", "noscript", "svg", "nav", "header", "footer", "aside", "iframe",
            "form", "button",
        ])
        .build();

    let converted = converter.convert(html).unwrap_or_else(|_| html.to_string());
    let cleaned = normalize_markdown_whitespace(&converted);

    (raw_title, cleaned)
}

fn normalize_markdown_whitespace(md: &str) -> String {
    let mut lines = Vec::new();
    let mut blank_streak = 0_usize;

    for raw in md.lines() {
        let trimmed_end = raw.trim_end();
        if trimmed_end.trim().is_empty() {
            blank_streak += 1;
            if blank_streak <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blank_streak = 0;
            lines.push(trimmed_end.to_string());
        }
    }

    lines.join("\n").trim().to_string()
}

fn build_snippet(markdown: &str) -> String {
    let collapsed: String = markdown
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("```"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out: String = collapsed.chars().take(220).collect();
    if collapsed.chars().count() > 220 {
        out.push_str("...");
    }
    out
}

fn truncate_markdown(text: &str, max_chars: usize, original_chars: usize) -> (String, bool) {
    if original_chars <= max_chars {
        return (text.to_string(), false);
    }

    let cutoff_byte = text
        .char_indices()
        .nth(max_chars)
        .map(|(idx, _)| idx)
        .unwrap_or(text.len());
    let slice = &text[..cutoff_byte];
    // Prefer breaking cleanly on a newline when one sits in the final 20% of the slice.
    let nice_end = slice
        .rfind('\n')
        .filter(|&pos| pos >= slice.len().saturating_mul(4) / 5)
        .unwrap_or(slice.len());

    let truncated = format!(
        "{}\n\n[... content truncated at {max_chars} characters (original: {original_chars} chars) ...]",
        slice[..nice_end].trim_end()
    );
    (truncated, true)
}
