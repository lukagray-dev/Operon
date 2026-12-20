//! JSON Schema and argument validation for `run_command`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Default subprocess timeout in seconds.
pub const DEFAULT_COMMAND_TIMEOUT_SECS: u64 = 30;
/// Minimum allowed timeout in seconds.
pub const MIN_COMMAND_TIMEOUT_SECS: u64 = 1;
/// Maximum allowed timeout in seconds.
pub const MAX_COMMAND_TIMEOUT_SECS: u64 = 300;

/// Validated arguments for `run_command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommandArgs {
    /// Non-empty shell command string.
    pub command: String,
    /// Optional working directory (relative to `workspace_dir`, or absolute; policy-guarded).
    pub cwd: Option<String>,
    /// Timeout in seconds (`1..=300`, default `30`).
    pub timeout_secs: u64,
}

#[derive(Debug, Deserialize)]
struct RawRunCommandArgs {
    command: Option<Value>,
    cwd: Option<Value>,
    timeout_secs: Option<Value>,
}

/// Returns `true` when PowerShell 7+ (`pwsh.exe`) is available on `PATH`.
#[cfg(windows)]
#[must_use]
pub fn has_pwsh_on_path() -> bool {
    use std::sync::OnceLock;
    static HAS_PWSH: OnceLock<bool> = OnceLock::new();
    *HAS_PWSH.get_or_init(|| {
        std::env::var_os("PATH").is_some_and(|paths| {
            std::env::split_paths(&paths).any(|dir| dir.join("pwsh.exe").is_file())
        })
    })
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.1), tailored to the host shell.
#[must_use]
pub fn tool_description() -> &'static str {
    #[cfg(windows)]
    {
        if has_pwsh_on_path() {
            "Execute a non-interactive PowerShell 7 (`pwsh`) command in a stateless subprocess (runs in `cwd` if provided, otherwise `workspace_dir` or `~/.operon/workspace`). Returns exit code, duration, and `stdout`/`stderr` (with `--- stderr ---` separator when both are present), capped at 10,000 characters. Use this for builds, tests, git commands, linters, or deleting files (`Remove-Item` / `del`). Prefer `read_file`, `edit_file`, `write_file`, `grep_search`, `glob_search`, and `list_dir` over shell equivalents (`cat`, `sed`, `Select-String`, `Get-ChildItem`). Chain dependent commands with `&&` where appropriate."
        } else {
            "Execute a non-interactive Windows PowerShell 5.1 (`powershell.exe`) command in a stateless subprocess (runs in `cwd` if provided, otherwise `workspace_dir` or `~/.operon/workspace`). Returns exit code, duration, and `stdout`/`stderr` (with `--- stderr ---` separator when both are present), capped at 10,000 characters. IMPORTANT: PowerShell 5.1 does NOT support `&&` or `||`—use `;` and check `$LASTEXITCODE` instead, and do not assume POSIX utilities (`awk`, `wc`, `grep`, `rm -rf`). Use this for builds, tests, git commands, linters, or deleting files (`Remove-Item` / `del`). Prefer `read_file`, `edit_file`, `write_file`, `grep_search`, `glob_search`, and `list_dir` over shell equivalents."
        }
    }
    #[cfg(not(windows))]
    {
        "Execute a non-interactive POSIX shell (`sh -c`) command in a stateless subprocess (runs in `cwd` if provided, otherwise `workspace_dir` or `~/.operon/workspace`). Returns exit code, duration, and `stdout`/`stderr` (with `--- stderr ---` separator when both are present), capped at 10,000 characters. Use this for builds, tests, git commands, linters, or deleting files (`rm`). Prefer `read_file`, `edit_file`, `write_file`, `grep_search`, `glob_search`, and `list_dir` over shell equivalents (`cat`, `sed`, `grep`, `find`). Chain dependent commands with `&&` where appropriate."
    }
}

/// Cross-provider JSON Schema for `run_command` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    #[cfg(windows)]
    let shell_hint = if has_pwsh_on_path() {
        "PowerShell 7 (`pwsh`) command to execute."
    } else {
        "Windows PowerShell 5.1 command to execute (no `&&`/`||`; use `;`)."
    };
    #[cfg(not(windows))]
    let shell_hint = "POSIX shell (`sh -c`) command to execute.";

    json!({
        "type": "object",
        "properties": {
            "command": {
                "type": "string",
                "description": shell_hint
            },
            "cwd": {
                "type": "string",
                "description": "Optional working directory (relative to workspace_dir or absolute; must be inside allowed_directories)."
            },
            "timeout_secs": {
                "type": "integer",
                "minimum": 1,
                "maximum": 300,
                "description": "Optional timeout in seconds (defaults to 30s if omitted, maximum 300s)."
            }
        },
        "required": ["command"]
    })
}

/// Validates raw JSON arguments into [`RunCommandArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<RunCommandArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"command": "cargo test --offline", "timeout_secs": 120}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'command' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawRunCommandArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'run_command' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let command = match raw.command {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'command' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'command' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'command'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let cwd = match raw.cwd {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            return Err((
                "Field 'cwd' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let timeout_secs = match raw.timeout_secs {
        None | Some(Value::Null) => DEFAULT_COMMAND_TIMEOUT_SECS,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'timeout_secs' must be an integer between {MIN_COMMAND_TIMEOUT_SECS} and {MAX_COMMAND_TIMEOUT_SECS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if !(MIN_COMMAND_TIMEOUT_SECS..=MAX_COMMAND_TIMEOUT_SECS).contains(&val) {
                return Err((
                    format!(
                        "Field 'timeout_secs' out of range: got {val}, expected {MIN_COMMAND_TIMEOUT_SECS}..={MAX_COMMAND_TIMEOUT_SECS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'timeout_secs' must be an integer between {MIN_COMMAND_TIMEOUT_SECS} and {MAX_COMMAND_TIMEOUT_SECS}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(RunCommandArgs {
        command,
        cwd,
        timeout_secs,
    })
}
