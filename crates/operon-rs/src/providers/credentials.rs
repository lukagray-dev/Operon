//! `SecretString` wrapper (redacts API keys in `Debug`/logs) and `ApiCredentials`.
//!
//! How it connects:
//! - Used by `config::schema::profile` (plain JSON BYOK storage) and `session::runner::http`
//!   (attaching `Authorization` / `x-api-key` / query-key headers without leaking secrets in logs).
