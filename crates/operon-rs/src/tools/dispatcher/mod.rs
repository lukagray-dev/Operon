//! Central tool registry, pre-execution validation, `ReadLedger`, and raw-text dispatch.
//!
//! How it connects:
//! - Owned by `session::runner` (`ToolDispatcher`), filtered at boot into
//!   `initial_snapshot.loaded_tools`.

pub mod dispatch;
pub mod ledger;
pub mod register;

pub use dispatch::{ToolDispatchContext, ToolDispatcher, ToolExecutionOutcome, format_tool_error};
pub use ledger::{ReadLedger, ReadRange};
pub use register::{build_loaded_tools_for_session, build_turn_tools, build_turn_tools_with_host};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) mod mcp;
