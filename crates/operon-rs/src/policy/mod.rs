//! Centralized `PermissionEvaluator` security gate, directory sandboxing, and Owner approval routing.
//!
//! How it connects:
//! - Invoked by `session::runner::tool_dispatch` before every Work or Connector tool execution.
//! - Bypassed strictly by AI Research mode (`mode == "research"`) which loads only web tools + `ask_question`.

pub mod approval;
pub mod evaluator;
pub mod path_guard;

pub use approval::{
    ApprovalDecision, format_policy_denied, format_user_declined, persist_allowed_root,
};
pub use evaluator::{
    PolicyEvaluation, evaluate_step_3_and_4, evaluate_tool_call, is_browser_tool, is_fs_tool,
    is_global_tool, static_tool_decision,
};
pub use path_guard::{
    PathBoundaryStatus, canonicalize_allowed_directories, canonicalize_with_ancestor,
    check_fs_path_boundary, extract_fs_tool_targets, resolve_fs_target_path,
    strip_read_range_suffix, strip_verbatim_str, strip_windows_verbatim_prefix,
    suggested_allowlist_root,
};
