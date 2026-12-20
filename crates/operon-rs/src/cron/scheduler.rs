//! Desktop scheduler. Claims are persisted before an isolated Work turn can produce effects.

use std::{fs::OpenOptions, time::Duration};

use chrono::{DateTime, TimeDelta, Utc};
use tokio::task::JoinSet;

use crate::config::schema::{CronJobConfig, SessionMode};
use crate::error::{OperonError, Result};
use crate::events::session::{SessionCommand, SessionEvent};
use crate::providers::ProviderHttpClient;
use crate::session::runner::{SessionRunner, TurnRequest};
use crate::session::store::{CreateSessionRequest, SessionStore};

use super::jobs::{mutate, next_run, workspace};

/// Exactly one live scheduler owns a data root. The OS releases ownership on process exit.
pub async fn run(store: SessionStore, http: ProviderHttpClient) -> Result<()> {
    let path = store.paths().root().join("scheduler.lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| OperonError::io(&path, e))?;
    fs2::FileExt::try_lock_exclusive(&lock).map_err(|e| OperonError::io(&path, e))?;
    if store
        .config()
        .load_cron()
        .await?
        .jobs
        .iter()
        .any(|job| job.last_status.as_deref() == Some("running"))
    {
        mutate(store.config(), |config| {
            for job in &mut config.jobs {
                if job.last_status.as_deref() == Some("running") {
                    job.last_status = Some("interrupted".into());
                }
            }
            Ok(())
        })
        .await?;
    }

    let mut cursor = Utc::now();
    let mut interval = tokio::time::interval(Duration::from_secs(2));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut runs = JoinSet::new();
    loop {
        tokio::select! {
            _ = interval.tick() => {
                let now = Utc::now();
                // Skip backlog after sleep or suspension. Keep ordinary polling jitter.
                let after = cursor.max(now - TimeDelta::seconds(10));
                match store.config().load_cron().await {
                    Ok(config) => {
                        for job in config.jobs {
                            let Some(due) = due_at(&job, after, now) else { continue };
                            let store = store.clone();
                            let http = http.clone();
                            runs.spawn(async move {
                                if let Err(error) = execute(store, http, job, due).await {
                                    tracing::warn!("scheduled run failed: {error}");
                                }
                            });
                        }
                        cursor = now;
                    }
                    Err(error) => tracing::warn!("could not read schedules: {error}"),
                }
            }
            Some(result) = runs.join_next() => {
                if let Err(error) = result { tracing::warn!("scheduled run task failed: {error}"); }
            }
        }
    }
}

fn due_at(job: &CronJobConfig, after: DateTime<Utc>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if !job.enabled
        || job.mode != SessionMode::Work
        || job.last_status.as_deref() == Some("running")
    {
        return None;
    }
    let last = job.last_run_at.as_deref().and_then(|at| at.parse().ok());
    let after = last.map_or(after, |last| after.max(last));
    next_run(&job.schedule, job.timezone.as_deref()?, after)
        .ok()
        .filter(|due| *due <= now)
}

async fn execute(
    store: SessionStore,
    http: ProviderHttpClient,
    job: CronJobConfig,
    due: DateTime<Utc>,
) -> Result<()> {
    let snapshot = job.clone();
    let stamp = due.to_rfc3339();
    let claim = stamp.clone();
    // If a user edited or deleted the job since polling, the stale snapshot cannot run.
    if !mutate(store.config(), move |config| {
        let Some(current) = config.jobs.iter_mut().find(|current| **current == snapshot) else {
            return Ok(false);
        };
        current.last_run_at = Some(claim);
        current.last_status = Some("running".into());
        current.last_session_id = None;
        Ok(true)
    })
    .await?
    {
        return Ok(());
    }

    let result = run_job(&store, http, &job, &stamp).await;
    let status = match result {
        Ok(status) => status,
        Err(error) => {
            tracing::warn!(job_id = %job.id, "scheduled task failed: {error}");
            "failed"
        }
    };
    update_run(&store, job.id, stamp, move |job| {
        job.last_status = Some(status.into())
    })
    .await
}

async fn update_run(
    store: &SessionStore,
    id: String,
    stamp: String,
    update: impl FnOnce(&mut CronJobConfig) + Send + 'static,
) -> Result<()> {
    mutate(store.config(), move |config| {
        if let Some(job) = config
            .jobs
            .iter_mut()
            .find(|job| job.id == id && job.last_run_at.as_ref() == Some(&stamp))
        {
            update(job);
        }
        Ok(())
    })
    .await
}

async fn run_job(
    store: &SessionStore,
    http: ProviderHttpClient,
    job: &CronJobConfig,
    stamp: &str,
) -> Result<&'static str> {
    let workspace_dir = workspace(store.config(), job.workspace_dir.as_deref()).await?;
    let session = store
        .create_session(CreateSessionRequest {
            mode: SessionMode::Work,
            host: None,
            workspace_dir,
            title: Some(job.name.clone()),
            connector_id: None,
        })
        .await?;
    let session_id = session.id.clone();
    update_run(store, job.id.clone(), stamp.to_owned(), move |job| {
        job.last_session_id = Some(session_id)
    })
    .await?;
    let run_session_id = session.id.clone();
    let runner = SessionRunner::new(store.clone(), http);
    let (mut events, commands, mut handle) = runner.spawn_turn(TurnRequest {
        session_id: session.id,
        text: job.prompt.clone(),
        attachments: Vec::new(),
        edit: None,
        provider: job
            .model_selection
            .as_ref()
            .map(|choice| choice.provider.clone()),
        model: job
            .model_selection
            .as_ref()
            .map(|choice| choice.model.clone()),
        reasoning_effort: None,
        auto_approve: Some(false),
        plan_mode: None,
        grill_mode: None,
    });
    let result = tokio::time::timeout(Duration::from_secs(900), async {
        let mut outcome = "failed";
        while let Some(event) = events.recv().await {
            match event {
                SessionEvent::ApprovalRequired { .. } | SessionEvent::AskQuestion { .. } => {
                    outcome = "needs_input";
                    let _ = commands.send(SessionCommand::Cancel).await;
                }
                SessionEvent::TurnComplete if outcome != "needs_input" => outcome = "ok",
                SessionEvent::Error { .. } | SessionEvent::Cancelled
                    if outcome != "needs_input" =>
                {
                    outcome = "failed"
                }
                SessionEvent::Done => break,
                _ => {}
            }
        }
        (&mut handle).await.map(|_| outcome).unwrap_or("failed")
    })
    .await;
    match result {
        Ok("ok") => {
            let config = store.config().load_cron().await?;
            let delivery = config
                .jobs
                .iter()
                .find(|current| {
                    current.id == job.id && current.enabled && current.delivery == job.delivery
                })
                .and_then(|current| current.delivery.as_ref());
            if let Some(delivery) = delivery {
                if let Err(error) = super::delivery::send(store, &run_session_id, delivery).await {
                    tracing::warn!(job_id = %job.id, "Schedule delivery failed: {error}");
                    // The turn succeeded. Never retry its side effects just to retry delivery.
                    return Ok("delivery_failed");
                }
            }
            Ok("ok")
        }
        Ok(outcome) => Ok(outcome),
        Err(_) => {
            let _ = commands.try_send(SessionCommand::Cancel);
            if tokio::time::timeout(Duration::from_secs(5), &mut handle)
                .await
                .is_err()
            {
                handle.abort();
                let _ = handle.await;
            }
            Ok("timed_out")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unclaimed_current_occurrences_are_eligible() {
        let now = "2026-12-19T09:00:00.050Z".parse().unwrap();
        let after = "2026-12-19T08:59:59.900Z".parse().unwrap();
        let mut job: CronJobConfig = serde_json::from_value(serde_json::json!({
            "id": "cron_test", "name": "Daily", "enabled": true, "schedule": "0 9 * * *",
            "mode": "work", "timezone": "UTC", "prompt": "Summarize", "delivery": null,
            "last_run_at": null, "last_status": null
        }))
        .unwrap();
        let due = due_at(&job, after, now).unwrap();
        job.last_status = Some("running".into());
        assert!(due_at(&job, after, now).is_none());
        job.last_status = Some("interrupted".into());
        job.last_run_at = Some(due.to_rfc3339());
        assert!(due_at(&job, after, now).is_none());
        job.last_run_at = None;
        assert!(due_at(&job, due, now).is_none());
        job.timezone = None;
        assert!(due_at(&job, after, now).is_none());
    }
}
