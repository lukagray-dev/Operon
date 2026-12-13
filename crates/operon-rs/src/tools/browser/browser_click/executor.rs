//! Core execution logic for `browser_click`.

use std::sync::Arc;

use crate::tools::browser::{
    BrowserClickRequest, BrowserErrorKind, BrowserHost, BrowserHostError,
};

use super::args::BrowserClickArgs;
use super::error::format_click_error;
use super::output::format_click_result;

/// Execution outcome returned to `tools::dispatcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserClickExecution {
    /// Raw-text banner or 3-part error.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
}

/// Executes `browser_click` against the attached [`BrowserHost`].
pub async fn execute(
    browser_host: Option<&Arc<dyn BrowserHost>>,
    args: &BrowserClickArgs,
) -> BrowserClickExecution {
    let Some(host) = browser_host else {
        return BrowserClickExecution {
            content: format_click_error(&BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "No BrowserHost backend is available on this surface.",
            )),
            is_error: true,
        };
    };

    match host
        .click(BrowserClickRequest {
            r#ref: args.r#ref.clone(),
            tab_id: args.tab_id,
            press_enter: args.press_enter,
        })
        .await
    {
        Ok(res) => BrowserClickExecution {
            content: format_click_result(&res),
            is_error: false,
        },
        Err(err) => BrowserClickExecution {
            content: format_click_error(&err),
            is_error: true,
        },
    }
}
