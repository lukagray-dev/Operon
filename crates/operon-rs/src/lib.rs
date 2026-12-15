//! Self-contained Operon core engine crate (`operon-rs`).
//!
//! What this file does:
//! - Declares every internal subsystem of the Operon engine as Rust modules
//!   (rather than splitting them into dozens of sub-crates).
//! - Exposes the public engine facade and `prelude` consumed by `operon-bridge`
//!   (which wraps this engine in JSON-RPC 2.0 for Desktop, VS Code, Chrome, and Mobile).
//!
//! How subsystems connect (bottom-to-top, acyclic flow):
//! - `error` & `events` & `providers` -> shared primitives (zero internal deps).
//! - `config` & `sync` & `policy` -> `~/.operon/` JSON/MD persistence, Drive sync, and security gates.
//! - `context` -> canonical message types, provider wire adapters, sanitizer, token tracker, compaction.
//! - `tools` & `mcp` -> built-in 21+ tools, 6 browser tools (`BrowserHost`), and MCP client.
//! - `session` -> core `SessionRunner` loop + bundle store for Work, Connector, and AI Research.
//! - `mcp` & `cron` -> external MCP servers/inbound connectors and scheduled jobs (non-mobile).

pub mod config;
pub mod context;
pub mod error;
pub mod events;
pub mod policy;
pub mod providers;
pub mod session;
pub mod sync;
pub mod tools;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod workspace_browser;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod cron;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod mcp;

/// Commonly imported Phase 1+ primitives re-exported for `operon-bridge` and integration tests.
pub mod prelude {
    pub use crate::config::{
        BootstrapReport, ConfigStore, OperonPaths, OperonWatcher, PathLockRegistry, SettingsBundle,
        bootstrap_operon_dir,
    };
    pub use crate::context::types::{MessageFeedbackValue, ReasoningEffort, SessionBundle};
    pub use crate::error::{OperonError, Result};
    pub use crate::events::{SessionCommand, SessionEvent, StorageChangedEvent, StorageScope};
    pub use crate::providers::{
        ApiCredentials, AuthStyle, ModelCatalogEntry, ModelConfig, ModelSpec, Provider,
        ProviderCapabilities, ProviderHttpClient, SUPPORTED_PROVIDERS, SecretString, WireFamily,
    };
    pub use crate::session::{
        CreateSessionRequest, FeedbackUpdateResult, SessionRunner, SessionStore, TurnAttachment,
        TurnRequest, WorkspaceBranchesResult, WorkspaceCheckoutResult, fork_session,
        rollback_session, set_message_feedback,
    };
    pub use crate::sync::device::{LocalDeviceIdentity, load_or_init_device_identity};
    pub use crate::sync::drive::{DriveEndpoints, DriveSyncEngine, SyncNowResult};
    pub use crate::sync::oauth::{
        AuthStatus, GoogleAuthManager, GoogleOAuthEndpoints, OAuthBrowserLauncher,
        OAuthClientOverride, TokenStore, VerifiedIdTokenClaims, verify_google_id_token,
        verify_id_token_with_client,
    };
    pub use crate::tools::memory::{
        MemoryFileContent, MemoryFileEntry, delete_memory_file, list_memory_files,
        read_memory_file, write_memory_file,
    };
}
