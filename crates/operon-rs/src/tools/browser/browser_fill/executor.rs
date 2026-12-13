//! Core execution logic for `browser_fill`.

use std::sync::Arc;

use crate::tools::browser::{BrowserErrorKind, BrowserHost, BrowserHostError};

use super::args::BrowserFillArgs;
use super::error::format_fill_error;
use super::output::format_fill_result;

/// Execution outcome returned to `tools::dispatcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserFillExecution {
    /// Raw-text batch fill banner or 3-part error.
    pub content: String,
    /// Whether any or all fields failed.
    pub is_error: bool,
}

/// Executes `browser_fill` sequentially over all target fields against [`BrowserHost`].
pub async fn execute(
    browser_host: Option<&Arc<dyn BrowserHost>>,
    args: &BrowserFillArgs,
) -> BrowserFillExecution {
    let Some(host) = browser_host else {
        return BrowserFillExecution {
            content: format_fill_error(&BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "No BrowserHost backend is available on this surface.",
            )),
            is_error: true,
        };
    };

    match host.fill(args.tab_id, args.fields.clone()).await {
        Ok(res) => {
            let (content, is_error) = format_fill_result(&res);
            BrowserFillExecution { content, is_error }
        }
        Err(err) => BrowserFillExecution {
            content: format_fill_error(&err),
            is_error: true,
        },
    }
}
