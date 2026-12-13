//! Core execution logic for `browser_tabs`.

use std::sync::Arc;

use crate::tools::browser::{
    BrowserErrorKind, BrowserHost, BrowserHostError, BrowserTabsAction, validate_http_https_url,
};

use super::args::BrowserTabsArgs;
use super::error::format_tabs_error;
use super::output::format_tabs_result;

/// Execution outcome returned to `tools::dispatcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserTabsExecution {
    /// Raw-text banner or 3-part error.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
}

/// Executes `browser_tabs` against the attached [`BrowserHost`].
pub async fn execute(
    browser_host: Option<&Arc<dyn BrowserHost>>,
    args: &BrowserTabsArgs,
) -> BrowserTabsExecution {
    let validated_action = match &args.action {
        BrowserTabsAction::Open { url } => match validate_http_https_url(url) {
            Ok(clean) => BrowserTabsAction::Open { url: clean },
            Err((what, fix)) => {
                return BrowserTabsExecution {
                    content: format_tabs_error(
                        &BrowserHostError::new(BrowserErrorKind::InvalidUrl, what).with_hint(fix),
                    ),
                    is_error: true,
                };
            }
        },
        other => other.clone(),
    };

    let Some(host) = browser_host else {
        return BrowserTabsExecution {
            content: format_tabs_error(&BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "No BrowserHost backend is available on this surface.",
            )),
            is_error: true,
        };
    };

    match host.tabs(validated_action).await {
        Ok(res) => BrowserTabsExecution {
            content: format_tabs_result(&res),
            is_error: false,
        },
        Err(err) => BrowserTabsExecution {
            content: format_tabs_error(&err),
            is_error: true,
        },
    }
}
