//! Cron expression scheduler reading `config/cron.json`, spawning isolated `wrk_<ULID>` sessions, and updating `last_run_at`/`last_status`.
