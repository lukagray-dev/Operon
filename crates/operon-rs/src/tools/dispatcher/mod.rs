//! Central tool registry, pre-execution validation, `ReadLedger`, and raw-text dispatch.
//!
//! How it connects:
//! - Owned by `session::runner` (`Dispatcher`), filtered at boot via `policy::evaluator` into `initial_snapshot.loaded_tools`.

pub mod dispatch;
pub mod ledger;
pub mod register;
