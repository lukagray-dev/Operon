//! Core execution logic for `browser_scroll`.

use std::sync::Arc;

use crate::tools::browser::{
    BrowserErrorKind, BrowserHost, BrowserHostError, BrowserScrollRequest,
};

use super::args::BrowserScrollArgs;
use super::error::format_scroll_error;
use super::output::format_scroll_result;

/// Execution outcome returned to `tools::dispatcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserScrollExecution {
    /// Raw-text banner or 3-part error.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
}

/// Executes `browser_scroll` against the attached [`BrowserHost`].
pub async fn execute(
    browser_host: Option<&Arc<dyn BrowserHost>>,
    args: &BrowserScrollArgs,
) -> BrowserScrollExecution {
    let Some(host) = browser_host else {
        return BrowserScrollExecution {
            content: format_scroll_error(&BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "No BrowserHost backend is available on this surface.",
            )),
            is_error: true,
        };
    };

    match host
        .scroll(BrowserScrollRequest {
            direction: args.direction,
            r#ref: args.r#ref.clone(),
            tab_id: args.tab_id,
        })
        .await
    {
        Ok(res) => BrowserScrollExecution {
            content: format_scroll_result(&res),
            is_error: false,
        },
        Err(err) => BrowserScrollExecution {
            content: format_scroll_error(&err),
            is_error: true,
        },
    }
}
