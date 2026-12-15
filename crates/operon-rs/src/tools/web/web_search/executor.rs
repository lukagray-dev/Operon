//! DuckDuckGo HTML/Lite web search executor powered by `reqwest` and `scraper`.
//!
//! What this file does:
//! - Queries DuckDuckGo's non-JS HTML endpoint (`https://html.duckduckgo.com/html/`)
//!   with zero API key required.
//! - Falls back once to `https://lite.duckduckgo.com/lite/` if the primary endpoint
//!   returns an HTTP error or anti-bot/rate-limit challenge page.
//! - Parses result titles, snippets, and unwraps `uddg=` redirect URLs using `scraper`.
//! - Never attempts to solve or bypass CAPTCHAs: if both endpoints challenge/block,
//!   returns a structured 3-part `WebSearchError::RateLimitedOrBlocked`.

use std::collections::HashSet;

use scraper::{Html, Selector};
use url::Url;

use super::args::WebSearchArgs;
use super::error::WebSearchError;
use super::output::SearchResultItem;

const DUCKDUCKGO_HTML_ENDPOINT: &str = "https://html.duckduckgo.com/html/";
const DUCKDUCKGO_LITE_ENDPOINT: &str = "https://lite.duckduckgo.com/lite/";

const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Executes `web_search` against DuckDuckGo HTML with one fallback to DuckDuckGo Lite.
pub async fn execute(
    client: &reqwest::Client,
    args: &WebSearchArgs,
) -> std::result::Result<Vec<SearchResultItem>, WebSearchError> {
    execute_with_endpoints(
        client,
        args,
        DUCKDUCKGO_HTML_ENDPOINT,
        DUCKDUCKGO_LITE_ENDPOINT,
    )
    .await
}

/// Testable entry point accepting custom primary and fallback endpoint URLs.
pub async fn execute_with_endpoints(
    client: &reqwest::Client,
    args: &WebSearchArgs,
    primary_url: &str,
    fallback_url: &str,
) -> std::result::Result<Vec<SearchResultItem>, WebSearchError> {
    match fetch_and_parse(client, primary_url, args, false).await {
        Ok(items) => Ok(items),
        Err(primary_err) => {
            // Try the Lite endpoint once if primary was rate-limited, challenged, or failed.
            match fetch_and_parse(client, fallback_url, args, true).await {
                Ok(items) => Ok(items),
                Err(fallback_err) => match (&primary_err, &fallback_err) {
                    (WebSearchError::RateLimitedOrBlocked { .. }, _) => Err(primary_err),
                    (_, WebSearchError::RateLimitedOrBlocked { .. }) => Err(fallback_err),
                    _ => Err(primary_err),
                },
            }
        }
    }
}

async fn fetch_and_parse(
    client: &reqwest::Client,
    endpoint: &str,
    args: &WebSearchArgs,
    is_lite: bool,
) -> std::result::Result<Vec<SearchResultItem>, WebSearchError> {
    let mut target = Url::parse(endpoint).map_err(|e| {
        WebSearchError::Network(format!("Invalid search endpoint '{endpoint}': {e}"))
    })?;
    target.query_pairs_mut().append_pair("q", &args.query);

    let resp = client
        .get(target)
        .header("User-Agent", BROWSER_USER_AGENT)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| WebSearchError::Network(format!("Search request failed: {e}")))?;

    let status = resp.status();
    let body = resp.text().await.map_err(|e| {
        WebSearchError::Network(format!("Failed reading search response body: {e}"))
    })?;

    if status.as_u16() == 202 || status.as_u16() == 429 || status.as_u16() == 403 {
        return Err(WebSearchError::RateLimitedOrBlocked {
            detail: format!("Search endpoint returned HTTP {}", status.as_u16()),
        });
    }

    if !status.is_success() {
        return Err(WebSearchError::Network(format!(
            "Search endpoint returned HTTP {}",
            status.as_u16()
        )));
    }

    if looks_like_bot_challenge(&body) {
        return Err(WebSearchError::RateLimitedOrBlocked {
            detail: "DuckDuckGo presented an automated request challenge".to_string(),
        });
    }

    let parsed = if is_lite {
        parse_duckduckgo_lite_html(&body, args.max_results)
    } else {
        let html_items = parse_duckduckgo_html(&body, args.max_results);
        if html_items.is_empty() {
            // Some mock/alternate HTML pages may use Lite selectors.
            parse_duckduckgo_lite_html(&body, args.max_results)
        } else {
            html_items
        }
    };

    Ok(parsed)
}

fn looks_like_bot_challenge(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("anomaly-modal")
        || lower.contains("challenge-form")
        || lower.contains("bots use duckduckgo")
        || lower.contains("unfortunately, bots")
}

/// Parses `html.duckduckgo.com/html/` search result cards using `scraper`.
#[must_use]
pub fn parse_duckduckgo_html(html: &str, max_results: usize) -> Vec<SearchResultItem> {
    let doc = Html::parse_document(html);
    let card_sel = Selector::parse(".result, .web-result").expect("valid card selector");
    let link_sel = Selector::parse("a.result__a, .result__title a").expect("valid link selector");
    let snippet_sel = Selector::parse(".result__snippet").expect("valid snippet selector");

    let mut items = Vec::new();
    let mut seen_urls = HashSet::new();

    for card in doc.select(&card_sel) {
        let classes = card.value().attr("class").unwrap_or("");
        if classes.split_whitespace().any(|c| c == "result--ad") {
            continue;
        }

        let Some(link) = card.select(&link_sel).next() else {
            continue;
        };
        let Some(raw_href) = link.value().attr("href") else {
            continue;
        };
        let Some(resolved_url) = unwrap_duckduckgo_url(raw_href) else {
            continue;
        };

        let title = collapse_whitespace(&link.text().collect::<String>());
        if title.is_empty() || !seen_urls.insert(resolved_url.clone()) {
            continue;
        }

        let snippet = card
            .select(&snippet_sel)
            .next()
            .map(|el| collapse_whitespace(&el.text().collect::<String>()))
            .unwrap_or_default();

        items.push(SearchResultItem {
            title,
            url: resolved_url,
            snippet,
        });

        if items.len() >= max_results {
            break;
        }
    }

    items
}

/// Parses `lite.duckduckgo.com/lite/` table-based search results using `scraper`.
#[must_use]
pub fn parse_duckduckgo_lite_html(html: &str, max_results: usize) -> Vec<SearchResultItem> {
    let doc = Html::parse_document(html);
    let link_sel = Selector::parse("a.result-link").expect("valid lite link selector");
    let snippet_sel = Selector::parse("td.result-snippet").expect("valid lite snippet selector");

    let links: Vec<_> = doc.select(&link_sel).collect();
    let snippets: Vec<String> = doc
        .select(&snippet_sel)
        .map(|el| collapse_whitespace(&el.text().collect::<String>()))
        .collect();

    let mut items = Vec::new();
    let mut seen_urls = HashSet::new();

    for (idx, link) in links.into_iter().enumerate() {
        let Some(raw_href) = link.value().attr("href") else {
            continue;
        };
        let Some(resolved_url) = unwrap_duckduckgo_url(raw_href) else {
            continue;
        };
        let title = collapse_whitespace(&link.text().collect::<String>());
        if title.is_empty() || !seen_urls.insert(resolved_url.clone()) {
            continue;
        }
        let snippet = snippets.get(idx).cloned().unwrap_or_default();

        items.push(SearchResultItem {
            title,
            url: resolved_url,
            snippet,
        });

        if items.len() >= max_results {
            break;
        }
    }

    items
}

/// Unwraps DuckDuckGo redirect links (`/l/?uddg=<url>` or `//duckduckgo.com/l/?uddg=<url>`)
/// and filters out non-HTTP(S) links and DuckDuckGo ad tracking links.
#[must_use]
pub fn unwrap_duckduckgo_url(raw_href: &str) -> Option<String> {
    let trimmed = raw_href.trim();
    if trimmed.is_empty() {
        return None;
    }

    let full_candidate = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.starts_with('/') {
        format!("https://duckduckgo.com{trimmed}")
    } else {
        trimmed.to_string()
    };

    let parsed = Url::parse(&full_candidate).ok()?;

    // Skip DuckDuckGo sponsored ad redirect links (`y.js`).
    if parsed
        .host_str()
        .is_some_and(|h| h.ends_with("duckduckgo.com"))
        && parsed.path().starts_with("/y.js")
    {
        return None;
    }

    if parsed
        .host_str()
        .is_some_and(|h| h.ends_with("duckduckgo.com"))
        && parsed.path().starts_with("/l/")
    {
        for (k, v) in parsed.query_pairs() {
            if k == "uddg" {
                let decoded = v.into_owned();
                if let Ok(inner) = Url::parse(&decoded)
                    && matches!(inner.scheme(), "http" | "https")
                {
                    return Some(inner.to_string());
                }
            }
        }
        return None;
    }

    if matches!(parsed.scheme(), "http" | "https") {
        Some(parsed.to_string())
    } else {
        None
    }
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
