//! JSON-RPC adapter for the engine's Schedule service.

use operon_rs::cron::jobs::{self, JobInput};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    BridgeState,
    protocol::{ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError},
};

#[derive(Deserialize)]
struct Edit {
    id: String,
    #[serde(flatten)]
    job: JobInput,
}

#[derive(Deserialize)]
struct Preview {
    schedule: String,
    timezone: String,
}

#[derive(Deserialize)]
struct JobId {
    id: String,
}

fn parse<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params)
        .map_err(|error| RpcError::new(ERR_INVALID_PARAMS, error.to_string()))
}

pub async fn handle(state: &BridgeState, method: &str, params: Value) -> Result<Value, RpcError> {
    let store = &state.config;
    let result = match method {
        "cron.preview" => {
            let input: Preview = parse(params)?;
            jobs::preview(&input.schedule, &input.timezone)
                .map(|next_run_at| json!({ "next_run_at": next_run_at }))
        }
        "cron.list" => jobs::list(store).await.map(|jobs| json!({ "jobs": jobs })),
        "cron.create" => jobs::save(store, None, parse(params)?)
            .await
            .map(|job| json!({ "job": job })),
        "cron.edit" => {
            let edit: Edit = parse(params)?;
            jobs::save(store, Some(edit.id), edit.job)
                .await
                .map(|job| json!({ "job": job }))
        }
        "cron.delete" => jobs::delete(store, parse::<JobId>(params)?.id)
            .await
            .map(|()| json!({ "ok": true })),
        _ => {
            return Err(RpcError::new(
                ERR_METHOD_NOT_FOUND,
                format!("method not found: {method}"),
            ));
        }
    };
    result.map_err(|error| RpcError::from_operon(&error))
}
