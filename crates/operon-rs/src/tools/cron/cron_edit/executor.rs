//! Delegate cron_edit to the same scheduling service used by the UI.

use super::super::parse;
use crate::config::ConfigStore;
use crate::cron::jobs;
use crate::error::Result;
use crate::tools::dispatcher::dispatch::ToolDispatchContext;
use serde_json::Value;

async fn run(ctx: &ToolDispatchContext<'_>, input: &Value) -> Result<String> {
    let store = ConfigStore::with_locks(ctx.paths.clone(), ctx.locks.clone());
    let args: super::args::Args = parse(input)?;
    Ok(super::output::format(
        &jobs::edit_from_tool(&store, args.id, args.job).await?,
    ))
}

/// Return a model-ready result with the same error conventions as other built-ins.
pub async fn execute(ctx: &ToolDispatchContext<'_>, input: &Value) -> (String, bool) {
    match run(ctx, input).await {
        Ok(content) => (content, false),
        Err(error) => (super::error::format(&error), true),
    }
}
