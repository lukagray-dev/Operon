//! Unified `OperonError` enum and `Result<T>` alias for `operon-rs`.
//!
//! What this file does:
//! - Centralizes domain errors across config I/O, Google OAuth/Drive sync, policy denials,
//!   LLM provider HTTP/stream failures, tool validation, and session persistence.
//!
//! How it connects:
//! - Used across every module inside `operon-rs` via `?` propagation.
//! - Mapped by `operon-bridge` into structured JSON-RPC 2.0 error codes and messages.

use std::path::PathBuf;

/// Engine-wide `Result` alias used across all `operon-rs` subsystems.
pub type Result<T> = std::result::Result<T, OperonError>;

/// Unified error type returned by every public and internal API in `operon-rs`.
#[derive(Debug, thiserror::Error)]
pub enum OperonError {
    /// Filesystem I/O failure, optionally annotated with the offending path.
    #[error("filesystem I/O error{}: {source}", format_path_suffix(.path))]
    Io {
        /// Path involved in the failed I/O operation, if known.
        path: Option<PathBuf>,
        /// Underlying OS error.
        #[source]
        source: std::io::Error,
    },

    /// JSON serialization or deserialization failure with domain context.
    #[error("JSON error ({context}): {source}")]
    Json {
        /// Human-readable description of what was being parsed or serialized.
        context: String,
        /// Underlying `serde_json` error.
        #[source]
        source: serde_json::Error,
    },

    /// Caller-supplied parameters or configuration failed domain validation.
    #[error("validation error: {0}")]
    Validation(String),

    /// Target filesystem path escaped an allowed workspace or memory root.
    #[error("path '{path}' is outside allowed root '{root}'")]
    PathOutsideRoot {
        /// Resolved or requested path that failed containment.
        path: String,
        /// Expected root directory boundary.
        root: String,
    },

    /// Attempted destructive action on a protected file such as `SOUL.md` or `MEMORY.md`.
    #[error("protected file cannot be modified or deleted: {0}")]
    ProtectedFile(String),

    /// Requested resource (session, config entry, memory file, or model) does not exist.
    #[error("not found: {0}")]
    NotFound(String),

    /// Google OAuth sign-in or token refresh is required before sync/remote access.
    #[error("authentication required: {0}")]
    AuthRequired(String),

    /// Paired Desktop/VS Code device is offline or unreachable on the remote relay.
    #[error("remote host offline: {0}")]
    RemoteOffline(String),

    /// Tool or directory request was blocked by `PermissionEvaluator`.
    #[error("permission denied: {0}")]
    PermissionDenied(String),

    /// Upstream LLM provider returned an HTTP error or invalid payload.
    #[error("provider '{provider}' error{}: {message}", format_status_suffix(*.status))]
    Provider {
        /// Provider identifier (e.g., `"openai"`, `"anthropic"`, `"gemini"`).
        provider: String,
        /// HTTP status code if the failure came from an HTTP response.
        status: Option<u16>,
        /// Redacted diagnostic message (never includes API keys).
        message: String,
    },

    /// Network/transport failure from `reqwest`.
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    /// Tool execution or argument schema validation failure.
    #[error("tool '{tool}' error: {message}")]
    Tool {
        /// Name of the tool that failed.
        tool: String,
        /// Diagnostic details.
        message: String,
    },

    /// Session lifecycle, store, or runner state error.
    #[error("session error: {0}")]
    Session(String),

    /// Filesystem watcher (`notify`) initialization or runtime error.
    #[error("watcher error: {0}")]
    Watcher(String),
}

impl OperonError {
    /// Builds an [`OperonError::Io`] tagged with the target filesystem path.
    #[must_use]
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: Some(path.into()),
            source,
        }
    }

    /// Builds an [`OperonError::Json`] tagged with the file or payload context.
    #[must_use]
    pub fn json(context: impl Into<String>, source: serde_json::Error) -> Self {
        Self::Json {
            context: context.into(),
            source,
        }
    }

    /// Maps this domain error into the canonical JSON-RPC 2.0 error code defined
    /// in `docs/RPC-AND-TRANSPORTS.md`.
    #[must_use]
    pub fn rpc_code(&self) -> i32 {
        match self {
            Self::Validation(_) | Self::NotFound(_) => -32602,
            Self::PermissionDenied(_) | Self::ProtectedFile(_) | Self::PathOutsideRoot { .. } => {
                -32001
            }
            Self::AuthRequired(_) => -32002,
            Self::RemoteOffline(_) => -32004,
            Self::Provider { .. } | Self::Http(_) => -32003,
            Self::Io { .. }
            | Self::Json { .. }
            | Self::Tool { .. }
            | Self::Session(_)
            | Self::Watcher(_) => -32603,
        }
    }
}

fn format_path_suffix(path: &Option<PathBuf>) -> String {
    match path {
        Some(p) => format!(" at '{}'", p.display()),
        None => String::new(),
    }
}

fn format_status_suffix(status: Option<u16>) -> String {
    match status {
        Some(code) => format!(" (HTTP {code})"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_codes_match_protocol_spec() {
        assert_eq!(OperonError::Validation("bad".into()).rpc_code(), -32602);
        assert_eq!(OperonError::NotFound("missing".into()).rpc_code(), -32602);
        assert_eq!(
            OperonError::PermissionDenied("blocked".into()).rpc_code(),
            -32001
        );
        assert_eq!(
            OperonError::ProtectedFile("SOUL.md".into()).rpc_code(),
            -32001
        );
        assert_eq!(
            OperonError::PathOutsideRoot {
                path: "/etc/passwd".into(),
                root: "/home/user/.operon/workspace".into(),
            }
            .rpc_code(),
            -32001
        );
        assert_eq!(
            OperonError::AuthRequired("sign in".into()).rpc_code(),
            -32002
        );
        assert_eq!(
            OperonError::Provider {
                provider: "openai".into(),
                status: Some(401),
                message: "unauthorized".into(),
            }
            .rpc_code(),
            -32003
        );
        assert_eq!(
            OperonError::io(
                "/tmp/x.json",
                std::io::Error::new(std::io::ErrorKind::NotFound, "missing"),
            )
            .rpc_code(),
            -32603
        );
    }

    #[test]
    fn error_display_includes_context() {
        let io_err = OperonError::io(
            "config.json",
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"),
        );
        assert!(io_err.to_string().contains("config.json"));

        let prov_err = OperonError::Provider {
            provider: "anthropic".into(),
            status: Some(429),
            message: "rate limited".into(),
        };
        assert_eq!(
            prov_err.to_string(),
            "provider 'anthropic' error (HTTP 429): rate limited"
        );
    }
}
