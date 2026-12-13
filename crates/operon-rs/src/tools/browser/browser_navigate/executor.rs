//! Core execution logic for `browser_navigate` with HTTP(S)-only URL scheme guard.

use std::sync::Arc;

use crate::tools::browser::{
    BrowserErrorKind, BrowserHost, BrowserHostError, BrowserNavigateAction,
    validate_http_https_url,
};

use super::args::BrowserNavigateArgs;
use super::error::format_navigate_error;
use super::output::format_navigate_result;

/// Execution outcome returned to `tools::dispatcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserNavigateExecution {
    /// Raw-text banner or 3-part error.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
}

/// Executes `browser_navigate` after enforcing the HTTP(S)-only scheme guard.
pub async fn execute(
    browser_host: Option<&Arc<dyn BrowserHost>>,
    args: &BrowserNavigateArgs,
) -> BrowserNavigateExecution {
    let validated_action = match &args.action {
        BrowserNavigateAction::Goto { url } => match validate_http_https_url(url) {
            Ok(clean) => BrowserNavigateAction::Goto { url: clean },
            Err((what, fix)) => {
                return BrowserNavigateExecution {
                    content: format_navigate_error(
                        &BrowserHostError::new(BrowserErrorKind::InvalidUrl, what).with_hint(fix),
                    ),
                    is_error: true,
                };
            }
        },
        other => other.clone(),
    };

    let Some(host) = browser_host else {
        return BrowserNavigateExecution {
            content: format_navigate_error(&BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "No BrowserHost backend is available on this surface.",
            )),
            is_error: true,
        };
    };

    match host.navigate(args.tab_id, validated_action).await {
        Ok(res) => BrowserNavigateExecution {
            content: format_navigate_result(&res),
            is_error: false,
        },
        Err(err) => BrowserNavigateExecution {
            content: format_navigate_error(&err),
            is_error: true,
        },
    }
}
