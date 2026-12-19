//! Model-facing adapters for the local Schedule service.

pub mod cron_create;
pub mod cron_delete;
pub mod cron_edit;
pub mod cron_list;

use crate::error::{OperonError, Result};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub const NAMES: &[&str] = &["cron_create", "cron_edit", "cron_delete", "cron_list"];

fn parse<T: DeserializeOwned>(input: &Value) -> Result<T> {
    serde_json::from_value(input.clone())
        .map_err(|error| OperonError::Validation(error.to_string()))
}
