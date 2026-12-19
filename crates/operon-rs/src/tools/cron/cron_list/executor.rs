//! Delegate cron_list to the same scheduling service used by the UI.

use crate::config::ConfigStore;
use crate::cron::jobs;
use crate::error::Result;
use crate::tools::dispatcher::dispatch::ToolDispatchContext;
use serde_json::Value;

async fn run(ctx: &ToolDispatchContext<'_>, _input: &Value) -> Result<String> {
    let store = ConfigStore::with_locks(ctx.paths.clone(), ctx.locks.clone());
    Ok(super::output::format(&jobs::list(&store).await?))
}

/// Return a model-ready result with the same error conventions as other built-ins.
pub async fn execute(ctx: &ToolDispatchContext<'_>, input: &Value) -> (String, bool) {
    match run(ctx, input).await {
        Ok(content) => (content, false),
        Err(error) => (super::error::format(&error), true),
    }
}
