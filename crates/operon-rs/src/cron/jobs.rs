//! Shared schedule validation and atomic job mutations for RPC and model tools.

use chrono::{DateTime, Timelike, Utc};
use chrono_tz::Tz;
use croner::Cron;
use serde::{Deserialize, Serialize};

use crate::config::ConfigStore;
use crate::config::atomic::{atomic_write_json, read_json_sync};
use crate::config::schema::{
    CronConfig, CronDeliveryConfig, CronJobConfig, CronModelConfig, SessionMode,
};
use crate::error::{OperonError, Result};
use crate::policy::path_guard::canonicalize_allowed_directories;

#[derive(Debug, Deserialize)]
pub struct JobInput {
    pub name: String,
    pub prompt: String,
    pub schedule: String,
    pub timezone: String,
    #[serde(default)]
    pub workspace_dir: Option<String>,
    #[serde(default)]
    pub delivery: Option<CronDeliveryConfig>,
    #[serde(default)]
    pub model_selection: Option<CronModelConfig>,
    #[serde(default = "enabled")]
    pub enabled: bool,
}

fn enabled() -> bool {
    true
}

#[derive(Serialize)]
pub struct JobView {
    #[serde(flatten)]
    pub job: CronJobConfig,
    pub next_run_at: Option<DateTime<Utc>>,
}

/// Use the same parser and timezone conversion for previews and the execution loop.
pub fn next_run(schedule: &str, timezone: &str, after: DateTime<Utc>) -> Result<DateTime<Utc>> {
    if schedule.split_whitespace().count() != 5 {
        return Err(OperonError::Validation(
            "Expected a five-field cron expression".into(),
        ));
    }
    let tz: Tz = timezone
        .parse()
        .map_err(|_| OperonError::Validation("Choose a valid IANA time zone".into()))?;
    let cron: Cron = schedule
        .parse()
        .map_err(|e| OperonError::Validation(format!("Invalid schedule: {e}")))?;
    // Croner advances an exclusive lower bound by one second. Floor the
    // subsecond portion so a poll at 59.9s can still see the next minute.
    let second = after
        .with_nanosecond(0)
        .expect("zero is a valid nanosecond");
    cron.find_next_occurrence(&second.with_timezone(&tz), false)
        .map(|time| time.with_timezone(&Utc))
        .map_err(|e| OperonError::Validation(format!("No future occurrence: {e}")))
}

pub fn preview(schedule: &str, timezone: &str) -> Result<DateTime<Utc>> {
    next_run(schedule, timezone, Utc::now())
}

pub async fn workspace(store: &ConfigStore, raw: Option<&str>) -> Result<Option<String>> {
    let Some(raw) = raw.filter(|raw| !raw.trim().is_empty()) else {
        return Ok(None);
    };
    let path = store.paths().expand_tilde(raw.trim())?;
    if !path.is_absolute() || !path.is_dir() {
        return Err(OperonError::Validation(
            "Choose an existing absolute workspace directory".into(),
        ));
    }
    let canonical = crate::policy::path_guard::strip_windows_verbatim_prefix(
        std::fs::canonicalize(&path).map_err(|error| OperonError::io(&path, error))?,
    );
    let permissions = store.load_permissions().await?;
    let roots = canonicalize_allowed_directories(store.paths(), &permissions.allowed_directories);
    if !roots.iter().any(|root| canonical.starts_with(root)) {
        return Err(OperonError::PermissionDenied(
            "Allow this workspace in Settings before scheduling it".into(),
        ));
    }
    Ok(Some(canonical.to_string_lossy().into_owned()))
}

/// A single lock covers the entire read-modify-write, including the scheduler's status updates.
pub(crate) async fn mutate<T: Send + 'static>(
    store: &ConfigStore,
    update: impl FnOnce(&mut CronConfig) -> Result<T> + Send + 'static,
) -> Result<T> {
    let path = store.paths().cron_json();
    let guard = store.locks().lock_for(&path).lock_owned().await;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        // The OS lock also serializes writes from other local host processes.
        let lock_path = path.with_extension("lock");
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| OperonError::io(&lock_path, e))?;
        fs2::FileExt::lock_exclusive(&lock).map_err(|e| OperonError::io(&lock_path, e))?;
        let mut config = read_json_sync(&path)?;
        let result = update(&mut config)?;
        atomic_write_json(&path, &config)?;
        Ok(result)
    })
    .await
    .map_err(|e| OperonError::Session(e.to_string()))?
}

pub async fn save(store: &ConfigStore, id: Option<String>, input: JobInput) -> Result<JobView> {
    save_job(store, id, input, true).await
}

/// Preserve UI-owned execution settings in the same transaction as the tool edit.
pub async fn edit_from_tool(
    store: &ConfigStore,
    id: String,
    mut input: JobInput,
) -> Result<JobView> {
    input.workspace_dir = None;
    input.delivery = None;
    input.model_selection = None;
    save_job(store, Some(id), input, false).await
}

async fn save_job(
    store: &ConfigStore,
    id: Option<String>,
    mut input: JobInput,
    update_execution: bool,
) -> Result<JobView> {
    input.name = input.name.trim().to_owned();
    input.prompt = input.prompt.trim().to_owned();
    if input.name.is_empty() || input.prompt.is_empty() {
        return Err(OperonError::Validation(
            "Supply a task name and instructions".into(),
        ));
    }
    if let Some(delivery) = &mut input.delivery {
        delivery.target_id = delivery.target_id.trim().to_owned();
        if !super::delivery::valid_target(delivery)
            || !store
                .load_mcp()
                .await?
                .servers
                .get(&delivery.connector_id)
                .is_some_and(|server| server.enabled)
        {
            return Err(OperonError::Validation(
                "Choose an enabled connector and a valid delivery target".into(),
            ));
        }
    }
    if input
        .model_selection
        .as_ref()
        .is_some_and(|choice| choice.provider.trim().is_empty() || choice.model.trim().is_empty())
    {
        return Err(OperonError::Validation(
            "Choose a provider and model together".into(),
        ));
    }
    let next = next_run(&input.schedule, &input.timezone, Utc::now())?;
    let workspace_dir = workspace(store, input.workspace_dir.as_deref()).await?;
    mutate(store, move |config| {
        let job = match id {
            Some(id) => config
                .jobs
                .iter_mut()
                .find(|job| job.id == id)
                .ok_or_else(|| OperonError::NotFound(id))?,
            None => {
                config.jobs.push(CronJobConfig {
                    id: format!("cron_{}", ulid::Ulid::new()),
                    name: String::new(),
                    prompt: String::new(),
                    schedule: String::new(),
                    enabled: false,
                    timezone: None,
                    workspace_dir: None,
                    model_selection: None,
                    mode: SessionMode::Work,
                    delivery: None,
                    last_run_at: None,
                    last_status: None,
                    last_session_id: None,
                });
                config.jobs.last_mut().expect("job just inserted")
            }
        };
        job.name = input.name;
        job.prompt = input.prompt;
        job.schedule = input.schedule;
        job.timezone = Some(input.timezone);
        if update_execution {
            job.workspace_dir = workspace_dir;
            job.delivery = input.delivery;
            job.model_selection = input.model_selection;
        }
        job.mode = SessionMode::Work;
        job.enabled = input.enabled;
        Ok(JobView {
            job: job.clone(),
            next_run_at: input.enabled.then_some(next),
        })
    })
    .await
}

pub async fn delete(store: &ConfigStore, id: String) -> Result<()> {
    mutate(store, move |config| {
        let index = config
            .jobs
            .iter()
            .position(|job| job.id == id)
            .ok_or_else(|| OperonError::NotFound(id))?;
        config.jobs.remove(index);
        Ok(())
    })
    .await
}

pub async fn list(store: &ConfigStore) -> Result<Vec<JobView>> {
    let now = Utc::now();
    Ok(store
        .load_cron()
        .await?
        .jobs
        .into_iter()
        .map(|job| {
            let next_run_at = job
                .timezone
                .as_deref()
                .filter(|_| job.enabled)
                .and_then(|timezone| next_run(&job.schedule, timezone, now).ok());
            JobView { job, next_run_at }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{OperonPaths, bootstrap_operon_dir};

    fn input(name: &str) -> JobInput {
        JobInput {
            name: name.into(),
            prompt: "Summarize this workspace".into(),
            schedule: "0 9 * * 1-5".into(),
            timezone: "Asia/Kolkata".into(),
            workspace_dir: None,
            delivery: None,
            model_selection: None,
            enabled: true,
        }
    }

    #[test]
    fn preview_uses_local_time_across_daylight_saving_and_weekends() {
        let friday = "2026-03-06T15:00:00Z".parse().unwrap();
        let monday = next_run("0 9 * * 1-5", "America/New_York", friday).unwrap();
        assert_eq!(
            monday,
            "2026-03-09T13:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert!(next_run("0 0 9 * * *", "UTC", friday).is_err());
        assert!(next_run("0 9 * * *", "Mars/Olympus", friday).is_err());
    }

    #[test]
    fn subsecond_polling_does_not_skip_a_minute_boundary() {
        let after = "2026-12-19T08:59:59.900Z".parse().unwrap();
        let occurrence = next_run("* * * * *", "UTC", after).unwrap();
        assert_eq!(occurrence.to_rfc3339(), "2026-12-19T09:00:00+00:00");
        let after = "2026-12-19T09:00:00.100Z".parse().unwrap();
        let occurrence = next_run("* * * * *", "UTC", after).unwrap();
        assert_eq!(occurrence.to_rfc3339(), "2026-12-19T09:01:00+00:00");
    }

    #[tokio::test]
    async fn concurrent_clients_preserve_jobs_and_runtime_fields() {
        let root = std::env::temp_dir().join(format!("operon-cron-{}", ulid::Ulid::new()));
        let paths = OperonPaths::from_root(&root);
        bootstrap_operon_dir(&paths).unwrap();
        let ui = ConfigStore::new(paths.clone());
        let model = ConfigStore::new(paths);
        let (first, second) = tokio::join!(
            save(&ui, None, input("UI job")),
            save(&model, None, input("Model job"))
        );
        let first = first.unwrap();
        second.unwrap();
        assert_eq!(list(&ui).await.unwrap().len(), 2);
        let id = first.job.id;
        let update_id = id.clone();
        mutate(&ui, move |config| {
            let job = config
                .jobs
                .iter_mut()
                .find(|job| job.id == update_id)
                .unwrap();
            job.last_status = Some("running".into());
            Ok(())
        })
        .await
        .unwrap();
        let mut edit = input("Renamed");
        edit.enabled = false;
        let edited = save(&model, Some(id.clone()), edit).await.unwrap();
        assert_eq!(edited.job.name, "Renamed");
        assert_eq!(edited.job.last_status.as_deref(), Some("running"));
        assert!(edited.next_run_at.is_none());
        let mut invalid = input("Invalid");
        invalid.schedule = "60 9 * * *".into();
        assert!(save(&ui, None, invalid).await.is_err());
        let mut outside = input("Outside");
        outside.workspace_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        assert!(matches!(
            save(&ui, None, outside).await,
            Err(OperonError::PermissionDenied(_))
        ));
        delete(&ui, id.clone()).await.unwrap();
        assert!(matches!(
            delete(&model, id).await,
            Err(OperonError::NotFound(_))
        ));
        assert_eq!(list(&ui).await.unwrap().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
