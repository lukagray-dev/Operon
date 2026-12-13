//! Browser automation tools (`browser_tools` — 6 tools) & transport-agnostic `BrowserHost` trait.
//!
//! What this module does:
//! - Defines the `BrowserHost` async trait implemented by `operon-bridge` for either:
//!   1. Chrome Native Messaging reverse-RPC (`host == "chrome"`, `browser.call` -> `rev_<ULID>`), or
//!   2. Desktop/VS Code Chromium CDP (`DesktopCdpBrowserHost`).
//! - Provides shared HTTP(S)-only URL validation, `[eN]` element ref normalization, tab ID
//!   argument parsers, and 3-part error formatting used across all 6 `browser_*` tools.
//! - Automatically omitted on Mobile (`#[cfg(not(any(target_os = "android", target_os = "ios")))]`).

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::tools::dispatcher::format_tool_error;

pub mod browser_click;
pub mod browser_fill;
pub mod browser_navigate;
pub mod browser_scroll;
pub mod browser_snapshot;
pub mod browser_tabs;
pub mod dom_script;

/// Boxed future returned by [`BrowserHost`] trait methods so the trait stays object-safe
/// (`Arc<dyn BrowserHost>`) without pulling in `async-trait`.
pub type BrowserFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Summary of a single open browser tab returned by `browser_tabs` and prompt context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTabInfo {
    /// Numeric browser tab identifier.
    pub id: i64,
    /// Current page `<title>` (or URL if untitled).
    pub title: String,
    /// Current tab URL.
    pub url: String,
    /// Whether this tab is currently active/focused.
    pub active: bool,
}

/// Requested action for `browser_tabs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum BrowserTabsAction {
    /// List all open tabs across browser windows.
    List,
    /// Activate/focus a specific numeric tab ID.
    Switch {
        /// Target browser tab ID.
        tab_id: i64,
    },
    /// Open a new tab navigated to a validated HTTP(S) URL.
    Open {
        /// Validated `http://` or `https://` URL.
        url: String,
    },
    /// Close a specific numeric tab ID.
    Close {
        /// Target browser tab ID.
        tab_id: i64,
    },
}

/// Result returned by [`BrowserHost::tabs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTabsResult {
    /// Open tabs after the action completes.
    pub tabs: Vec<BrowserTabInfo>,
    /// Currently active tab ID, if any tab is active.
    #[serde(default)]
    pub active_tab_id: Option<i64>,
    /// Optional status summary (e.g., `"opened"` or `"closed"`).
    #[serde(default)]
    pub note: Option<String>,
}

/// Requested navigation operation for `browser_navigate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum BrowserNavigateAction {
    /// Navigate directly to a validated `http://` or `https://` URL.
    Goto {
        /// Target URL.
        url: String,
    },
    /// Go back one entry in tab session history.
    Back,
    /// Go forward one entry in tab session history.
    Forward,
    /// Reload the current tab.
    Reload,
}

/// Result returned by [`BrowserHost::navigate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserNavigateResult {
    /// Numeric tab ID that was navigated.
    pub tab_id: i64,
    /// Page title after navigation settled.
    pub title: String,
    /// Final page URL after navigation settled.
    pub url: String,
    /// Human-readable status string (`"loaded"`, etc.).
    #[serde(default)]
    pub status: String,
}

/// Parameters passed to [`BrowserHost::snapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSnapshotRequest {
    /// Optional target tab ID (`None` = currently active tab).
    #[serde(default)]
    pub tab_id: Option<i64>,
    /// Character ceiling applied to page text + interactive tree output (`1000..=50000`).
    pub max_chars: usize,
    /// Whether to capture a viewport screenshot when the active model supports vision.
    pub include_screenshot: bool,
}

/// Single interactive DOM/ARIA element captured by `browser_snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSnapshotElement {
    /// Short deterministic element ref assigned for the current snapshot (`"e1"`, `"e2"`, ...).
    pub r#ref: String,
    /// Accessible role (`"textbox"`, `"button"`, `"combobox"`, `"checkbox"`, `"link"`, etc.).
    pub role: String,
    /// Accessible label or visible text.
    pub name: String,
    /// Current field value (masked if `type="password"`).
    #[serde(default)]
    pub value: Option<String>,
    /// Checked state for checkboxes/radios/switches.
    #[serde(default)]
    pub checked: Option<bool>,
    /// Whether the control is marked `required` / `aria-required="true"`.
    #[serde(default)]
    pub required: bool,
    /// Whether the control is disabled.
    #[serde(default)]
    pub disabled: bool,
    /// Available option labels for `<select>` / combobox controls.
    #[serde(default)]
    pub options: Vec<String>,
}

/// Snapshot payload returned by [`BrowserHost::snapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSnapshotResult {
    /// Tab ID inspected.
    pub tab_id: i64,
    /// Page title.
    pub title: String,
    /// Page URL.
    pub url: String,
    /// Interactive elements assigned `[e1]..[eN]` handles in this tab.
    #[serde(default)]
    pub elements: Vec<BrowserSnapshotElement>,
    /// Extracted readable page text (`document.body.innerText`).
    #[serde(default)]
    pub page_text: String,
    /// Whether output was truncated to stay within `max_chars`.
    #[serde(default)]
    pub truncated: bool,
    /// Optional base64-encoded PNG/JPEG viewport screenshot.
    #[serde(default)]
    pub screenshot_base64: Option<String>,
    /// MIME type for `screenshot_base64` (`"image/png"` or `"image/jpeg"`).
    #[serde(default)]
    pub screenshot_mime_type: Option<String>,
}

/// Parameters passed to [`BrowserHost::click`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserClickRequest {
    /// Normalized element ref without brackets (e.g., `"e5"`).
    pub r#ref: String,
    /// Optional target tab ID (`None` = active tab).
    #[serde(default)]
    pub tab_id: Option<i64>,
    /// Whether to dispatch an `Enter` key press after clicking/focusing.
    pub press_enter: bool,
}

/// Outcome returned by [`BrowserHost::click`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserClickResult {
    /// Tab ID where the click occurred.
    pub tab_id: i64,
    /// Clicked element ref (`"e5"`).
    pub r#ref: String,
    /// Element role (`"button"`, `"link"`, etc.).
    pub role: String,
    /// Element accessible label.
    pub label: String,
    /// Tab URL immediately after the click settled.
    pub current_url: String,
}

/// Single form field update inside a `browser_fill` batch call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserFillField {
    /// Normalized element ref without brackets (e.g., `"e1"`).
    pub r#ref: String,
    /// Text to type or option value/label to select.
    pub value: String,
}

/// Per-field outcome returned inside [`BrowserFillResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserFillFieldOutcome {
    /// Target element ref (`"e1"`).
    pub r#ref: String,
    /// Element role (`"textbox"`, `"combobox"`, `"checkbox"`, etc.).
    pub role: String,
    /// Element accessible label.
    pub label: String,
    /// Whether updating this field succeeded.
    pub ok: bool,
    /// Selected option label for `<select>`/`combobox` fields (omitted for text/passwords).
    #[serde(default)]
    pub selected_value: Option<String>,
    /// Diagnostic failure message when `ok == false`.
    #[serde(default)]
    pub error: Option<String>,
}

/// Outcome returned by [`BrowserHost::fill`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserFillResult {
    /// Tab ID where fields were filled.
    pub tab_id: i64,
    /// Sequential per-field results preserving input order.
    pub outcomes: Vec<BrowserFillFieldOutcome>,
}

/// Scroll direction accepted by `browser_scroll`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserScrollDirection {
    /// Scroll upward by ~75% of viewport/container height.
    Up,
    /// Scroll downward by ~75% of viewport/container height.
    Down,
    /// Jump to top (`y = 0`).
    Top,
    /// Jump to bottom (`y = scrollHeight`).
    Bottom,
}

impl BrowserScrollDirection {
    /// Lowercase direction label used in raw-text banners.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

/// Parameters passed to [`BrowserHost::scroll`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserScrollRequest {
    /// Scroll direction.
    pub direction: BrowserScrollDirection,
    /// Optional scrollable container ref (`None` = main viewport).
    #[serde(default)]
    pub r#ref: Option<String>,
    /// Optional target tab ID (`None` = active tab).
    #[serde(default)]
    pub tab_id: Option<i64>,
}

/// Outcome returned by [`BrowserHost::scroll`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserScrollResult {
    /// Tab ID scrolled.
    pub tab_id: i64,
    /// Direction executed.
    pub direction: BrowserScrollDirection,
    /// Resulting vertical scroll offset in pixels.
    pub y_offset: i64,
    /// Total scrollable height in pixels.
    pub scroll_height: i64,
}

/// Structured error categories emitted by [`BrowserHost`] implementations so tools
/// format exact 3-part self-correcting recovery banners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserErrorKind {
    /// URL failed HTTP(S)-only scheme validation.
    InvalidUrl,
    /// Element ref (`[eN]`) is missing, expired, or detached from the DOM.
    StaleElementRef,
    /// Requested numeric `tab_id` does not exist.
    TabNotFound,
    /// Browser has no active HTTP(S) tab to inspect or control.
    NoActiveTab,
    /// Browser bridge or Chromium CDP backend is unavailable.
    Unavailable,
    /// Reverse-RPC or CDP command timed out.
    Timeout,
    /// Generic host execution failure.
    HostError,
}

/// Error returned by [`BrowserHost`] methods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserHostError {
    /// Machine-readable error category.
    pub kind: BrowserErrorKind,
    /// Specific failure description (`What failed`).
    pub message: String,
    /// Optional context note (`Context`).
    #[serde(default)]
    pub context: Option<String>,
    /// Optional recovery instruction (`How to fix`).
    #[serde(default)]
    pub hint: Option<String>,
}

impl BrowserHostError {
    /// Constructs a [`BrowserHostError`] with explicit category and message.
    #[must_use]
    pub fn new(kind: BrowserErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            context: None,
            hint: None,
        }
    }

    /// Attaches optional context details.
    #[must_use]
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Attaches optional recovery guidance.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// Transport-agnostic browser automation backend implemented by `operon-bridge`.
pub trait BrowserHost: Send + Sync {
    /// Lists, switches, opens, or closes browser tabs.
    fn tabs(
        &self,
        action: BrowserTabsAction,
    ) -> BrowserFuture<'_, Result<BrowserTabsResult, BrowserHostError>>;

    /// Navigates a tab to an HTTP(S) URL or triggers back/forward/reload.
    fn navigate(
        &self,
        tab_id: Option<i64>,
        action: BrowserNavigateAction,
    ) -> BrowserFuture<'_, Result<BrowserNavigateResult, BrowserHostError>>;

    /// Captures readable page text, `[e1]..[eN]` interactive refs, and optional screenshot.
    fn snapshot(
        &self,
        req: BrowserSnapshotRequest,
    ) -> BrowserFuture<'_, Result<BrowserSnapshotResult, BrowserHostError>>;

    /// Clicks, focuses, or toggles an interactive `[eN]` element ref.
    fn click(
        &self,
        req: BrowserClickRequest,
    ) -> BrowserFuture<'_, Result<BrowserClickResult, BrowserHostError>>;

    /// Batch-fills multiple form inputs/selects using `[eN]` element refs.
    fn fill(
        &self,
        tab_id: Option<i64>,
        fields: Vec<BrowserFillField>,
    ) -> BrowserFuture<'_, Result<BrowserFillResult, BrowserHostError>>;

    /// Scrolls the viewport or a scrollable element ref.
    fn scroll(
        &self,
        req: BrowserScrollRequest,
    ) -> BrowserFuture<'_, Result<BrowserScrollResult, BrowserHostError>>;

    /// Lightweight query returning the active tab summary for per-turn prompt injection.
    fn active_tab_summary(&self) -> BrowserFuture<'_, Option<BrowserTabInfo>>;
}

/// Validates that `raw_url` uses strictly `http://` or `https://` with a non-empty host.
///
/// Rejects `file://`, `chrome://`, `edge://`, `about:`, `javascript:`, `data:`, and malformed URLs
/// to prevent local-file or privileged browser-UI navigation (`docs/TOOLS-AND-RESEARCH.md` §4.2).
pub fn validate_http_https_url(raw_url: &str) -> Result<String, (String, String)> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err((
            "URL must not be empty.".to_string(),
            r#"Provide a full http:// or https:// URL. Example: "https://example.com""#.to_string(),
        ));
    }

    let parsed = Url::parse(trimmed).map_err(|err| {
        (
            format!("Invalid URL '{trimmed}': {err}"),
            r#"Provide a valid http:// or https:// URL. Example: "https://example.com""#.to_string(),
        )
    })?;

    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err((
            format!("Unsupported URL scheme '{scheme}://': only http:// and https:// URLs are permitted."),
            r#"Use an http:// or https:// URL (file://, chrome://, javascript:, and data: URLs are blocked)."#.to_string(),
        ));
    }

    if parsed.host_str().is_none_or(str::is_empty) {
        return Err((
            format!("URL '{trimmed}' is missing a host name."),
            r#"Provide a complete URL with a domain host. Example: "https://example.com""#.to_string(),
        ));
    }

    Ok(parsed.to_string())
}

/// Normalizes an element reference (`"[e5]"` or `"e5"`) into canonical `"e5"` form.
pub fn normalize_element_ref(raw_ref: &str) -> Result<String, String> {
    let trimmed = raw_ref.trim();
    let stripped = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed)
        .trim();

    let Some(digits) = stripped.strip_prefix('e').or_else(|| stripped.strip_prefix('E')) else {
        return Err(format!(
            "Invalid element ref '{raw_ref}': expected an [eN] handle such as 'e5' from `browser_snapshot`."
        ));
    };

    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "Invalid element ref '{raw_ref}': expected 'e' followed by digits (e.g., 'e1', 'e5')."
        ));
    }

    Ok(format!("e{digits}"))
}

/// Parses an optional numeric `tab_id` field from JSON tool arguments.
pub fn parse_optional_tab_id(
    val: Option<&Value>,
    example: &str,
) -> Result<Option<i64>, (String, String)> {
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .filter(|&id| id > 0)
            .map(Some)
            .ok_or_else(|| {
                (
                    format!("Field 'tab_id' must be a positive integer (got {n})."),
                    example.to_string(),
                )
            }),
        Some(_) => Err((
            "Field 'tab_id' must be a positive integer.".to_string(),
            example.to_string(),
        )),
    }
}

/// Parses a required numeric `tab_id` field from JSON tool arguments.
pub fn parse_required_tab_id(
    val: Option<&Value>,
    action: &str,
    example: &str,
) -> Result<i64, (String, String)> {
    match parse_optional_tab_id(val, example)? {
        Some(id) => Ok(id),
        None => Err((
            format!("Field 'tab_id' is required when action='{action}'."),
            example.to_string(),
        )),
    }
}

/// Converts a [`BrowserHostError`] into Operon's canonical 3-part self-correcting error banner.
#[must_use]
pub fn format_browser_host_error(tool_name: &str, err: &BrowserHostError) -> String {
    let (category, default_context, default_hint) = match err.kind {
        BrowserErrorKind::InvalidUrl => (
            "Invalid URL",
            "Only http:// and https:// URLs are permitted.",
            "Pass a valid http:// or https:// URL.",
        ),
        BrowserErrorKind::StaleElementRef => (
            "Stale Element Ref",
            "Cached element refs become invalid after navigation, re-render, or DOM removal.",
            "Call `browser_snapshot` again to retrieve fresh [eN] element refs, then retry.",
        ),
        BrowserErrorKind::TabNotFound => (
            "Tab Not Found",
            "The specified tab_id is no longer open.",
            r#"Call `browser_tabs` with {"action": "list"} to inspect currently open tab IDs."#,
        ),
        BrowserErrorKind::NoActiveTab => (
            "No Active Tab",
            "No inspectable HTTP(S) browser tab is currently active.",
            r#"Open a page first with `browser_tabs` ({"action": "open", "url": "https://..."}) or switch tabs."#,
        ),
        BrowserErrorKind::Unavailable => (
            "Browser Host Unavailable",
            "No live browser backend is connected or Chromium could not be reached.",
            "Ensure Chrome/Edge is available (or use Operon inside the Chrome Side Panel).",
        ),
        BrowserErrorKind::Timeout => (
            "Browser Timeout",
            "The browser host did not respond before the timeout elapsed.",
            "Retry the browser action or check whether the tab is still loading.",
        ),
        BrowserErrorKind::HostError => (
            "Browser Action Failed",
            "The browser host encountered an execution error.",
            "Call `browser_snapshot` to inspect the current tab state before retrying.",
        ),
    };

    format_tool_error(
        category,
        tool_name,
        &err.message,
        err.context.as_deref().unwrap_or(default_context),
        err.hint.as_deref().unwrap_or(default_hint),
    )
}
