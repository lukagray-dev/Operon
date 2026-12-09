//! Centralized `PermissionEvaluator` security gate, directory sandboxing, and Owner approval routing.
//!
//! How it connects:
//! - Invoked by `session::runner::tool_dispatch` before every Work or Connector tool execution.
//! - Bypassed strictly by AI Research mode (`mode == "research"`) which loads only web tools + `ask_question`.

pub mod approval;
pub mod evaluator;
pub mod path_guard;
