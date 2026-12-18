# Operon Tools & Grounded Research Specification (`docs/TOOLS-AND-RESEARCH.md`)

This document defines the canonical tool taxonomy, LLM-facing tool descriptions (injected into `initial_snapshot.loaded_tools`), cross-provider JSON input schemas, **pure raw-text `tool_result` contracts**, self-correcting error recovery, and the grounded AI Research web search/fetch pipeline implemented inside `crates/operon-rs`.

---

## 1. Architectural Principles, Portability & Error Contract

### 1.1 Directory-Dependency Taxonomy

Every built-in tool in Operon belongs to one of three categories based on whether its primary target is a local filesystem path, a path-independent global capability, or a host browser session:

1. **Filesystem Tools (`fs_tools`) — Path-Dependent (7 Tools):**
   * `read_files`, `list_dir`, `glob_search`, `grep_search`, `write_file`, `edit_file`, `view_media`.
   * Governed by `allowed_directories` in `~/.operon/config/permissions.json` (Step 2 of `PermissionEvaluator`), with explicit blocks on `~/.operon/memory/` unless allowlisted.

2. **Global Tools (`global_tools`) — Path-Independent (15 Tools):**
   * `run_command`, `web_search`, `web_fetch`, `memory_search`, `memory_read`, `memory_write`, `memory_edit`, `memory_list`, `memory_delete`, `subagent`, `todo_create`, `todo_update`, `todo_list`, `create_plan` (turn-scoped to `/plan`), and `ask_question`.
   * Do not take workspace directory paths as primary inputs (`todo_*`, `create_plan`, and `ask_question` remain exempt from per-tool `permissions.json` rules as defined in `docs/PERMISSION-and-TOOLS.md`).

3. **Browser Tools (`browser_tools`) — Host-Bound (6 Tools):**
   * `browser_tabs`, `browser_navigate`, `browser_snapshot`, `browser_click`, `browser_fill`, `browser_scroll`.
   * Omitted on `mobile`. Executed via `BrowserHost` over Chrome Native Messaging (`host == "chrome"`) or Desktop CDP / an attached Chrome bridge (`host == "desktop"`, `vscode`, etc.).

### 1.2 Universal Raw-Text Format, Cross-Provider Schemas & Small-Model Ergonomics

* **Pure Raw Text Output:** Every tool returns **pure raw text** (never serialized JSON) inside `ContentBlock::ToolResult.content`, framed by uniform `=== <Summary Header> ===` banners. This eliminates JSON-escaping overhead, reduces token usage, and keeps LLM context windows clean.
* **Batch-First Tool Descriptions:** Every tool that supports multi-item execution (`read_files`, `write_file`, `edit_file`, `grep_search`, `view_media`, `memory_read`, `memory_write`, `memory_edit`, `todo_create`, `todo_update`, `browser_fill`) explicitly instructs the model in its `description` to **prefer batching multiple targets/operations into a single tool call** rather than issuing sequential one-by-one tool calls.
* **Shallow, Non-Conditional Schemas (1B–3B Friendly):** Full-file writes (`write_file`, `memory_write`) are separated from search-and-replace edits (`edit_file`, `memory_edit`) so every tool avoids conditional `content`-vs-`edits` branching and keeps nesting shallow with clear `required` fields.
* **Cross-Provider Schema Portability:**
  * **No `oneOf` or `default` in JSON Schemas:** Union operators (`oneOf`) and `"default"` keys are omitted from `input_schema` (because Google Gemini's OpenAPI-subset `FunctionDeclaration.parameters` rejects them and small models perform better on single uniform types). All defaults are documented inside each parameter's `description` and applied deterministically in Rust.
  * **Adapter Stripping & Rust Validation:** Provider adapters strip any validation keywords unsupported by a target provider endpoint (such as `minimum`, `maximum`, `minItems`, or `maxItems` on legacy endpoints), while `operon-rs` always enforces all bounds deterministically in Rust before tool execution.
  * **Constrained Decoding Without Forced Temperature:** Never force or override `temperature` on tool turns (preserve each provider/model's native default or user-configured value so thinking models and creative file generation are unaffected). Instead, enable strict/grammar-constrained schema decoding where supported (`strict: true` on OpenAI-compatible APIs, GBNF grammars on local runners) paired with deterministic Rust validation.

### 1.3 Self-Correcting Error & Validation Contract

Every tool failure (`is_error: true`) acts as a structured recovery prompt rather than an opaque crash or raw parser exception:

* **Universal 3-Part Error Format:**

  ```text
  === ERROR: <Category> (<tool_name>) ===
  What failed: <specific invalid field, missing target, failed hunk, or policy block>
  Context: <resolved absolute path / actual line count / cwd / whether disk was modified>
  How to fix: <concrete next step + 1-line copyable usage example>
  ```

* **Pre-Execution Schema Validation:** Malformed JSON arguments, missing required fields, wrong types, or out-of-range integers are intercepted in Rust before tool execution. Raw `serde_json` errors are never sent to the model; instead, the runtime returns `=== ERROR: Invalid Arguments (<tool_name>) ===` naming the exact field and showing a minimal valid JSON example.
* **Zero Empty Outputs:** Commands and searches with empty results (`run_command`, `glob_search`, `grep_search`, `list_dir`, `memory_list`, `todo_list`) **never** return an empty string `""`. They always return an explicit `=== ... ===` status header (and a search-broadening hint when `0` matches are found).
* **Recoverable vs. Terminal `PermissionEvaluator` Denials:**
  * *Policy `"deny"`:* Explicitly states `DENIED BY POLICY: '<tool>' is disabled in permissions.json. Do NOT retry this tool; use an alternative approach or inform the user.`
  * *User declined `"ask"`:* States `DECLINED BY USER: The user declined this action. Do not repeat the identical call; ask via ask_question or proceed differently.`

---

## 2. Filesystem Tools (`fs_tools` — `crates/operon-rs`)

All relative paths in `fs_tools` resolve against `session.workspace_dir`. If `session.workspace_dir` is `null` and a relative path is supplied, the tool fails immediately with `is_error: true`.

### 2.1 `read_files`

* **LLM Tool Description (`description`):**
  > Read the contents of one or more UTF-8 text files in a single call. Supports targeted line-range suffixes (`path#1-25` for lines 1–25, `path#45-EOF` for line 45 to end of file, or `path` with no `#` to read from line 1). Always prefer batching multiple files into a single `read_files` call instead of calling `read_files` repeatedly one file at a time. Automatically rejects binary files and caps full-file reads at 1,000 lines—use `#start-end` suffixes to inspect large files efficiently.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "paths": {
        "type": "array",
        "items": { "type": "string" },
        "minItems": 1,
        "description": "One or more relative or absolute file paths, optionally suffixed with #<start>-<end> or #<start>-EOF (1-indexed, inclusive). Pass all files needed for the current step together in one array."
      }
    },
    "required": ["paths"]
  }
  ```

* **Execution Rules:**
  1. **Forgiving Range Parsing:** Splits on the rightmost `#` (or `:` when not part of a Windows drive prefix like `C:\`) if followed by `<start>-<end>`, `L<start>-L<end>`, or `<start>-EOF` (1-indexed, inclusive). Files whose literal name contains `#` without a valid range suffix are read as full paths. If a malformed range suffix is supplied or `start > total_lines`, returns an explicit range hint with the file's actual total line count (`File has 84 lines; requested #100-150. Retry with #1-84.`).
  2. **Missing-File Self-Correction:** If a path does not exist, reports the resolved absolute path checked against `workspace_dir` plus up to 5 closest matching filenames from `glob_search` (`Did you mean: ...?`).
  3. **Binary File Guard:** Inspects the first 8 KB for NUL bytes (`0x00`) and checks known binary extensions (`.exe`, `.dll`, `.so`, `.dylib`, `.apk`, `.ipa`, `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.mp4`, `.zip`, `.tar`, `.gz`, `.pdf`, `.wasm`, etc.). Binary files are rejected per-entry without aborting sibling files in a multi-file call.
  4. **Context-Window Guard (1,000-Line Cap):** When no `#` range is specified and a file exceeds **1,000 lines**, `read_files` outputs only lines `1` to `1000` and includes an explicit warning banner instructing the model to use `#start-end` targeted reading.

* **Raw-Text Output Format:**

  ```text
  === relative/path/to/file1.txt | Line 1 to 25 ===
  fn main() {
      println!("Hello, world!");
  }
  === relative/path/to/file2.txt | Line 14 to 31 ===
  <raw-text-content>
  === relative/path/to/file3.txt | Line 45 to End Of File ===
  <raw-text-content>
  === relative/path/to/file4.txt | Line 1 to 1000: File is too big (5380 lines total). Complete file reading may bloat your context window. Use targeted reading with `#` limits ===
  <raw-text-content>
  === assets/logo.png | ERROR: Binary file detected (image/png). Use `view_media` for supported images/videos. ===
  ```

* **Error Semantics:** Sets `is_error: true` only if **all** requested paths fail (missing file, permission denied, invalid line range, or binary-only request). Partial multi-file reads return `is_error: false` with inline `=== <path> | ERROR: ... ===` blocks for failed entries.

---

### 2.2 `list_dir`

* **LLM Tool Description (`description`):**
  > List files and subdirectories inside a directory with `[DIR]` / `[FILE]` type tags and human-readable sizes (`B`, `KB`, `MB`, `GB`). Use the `depth` parameter (1 to 10; defaults to 1 if omitted) to inspect nested directory trees in a single call instead of traversing folders one level at a time. Capped at 1,000 entries.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "path": {
        "type": "string",
        "description": "Relative or absolute directory path (defaults to workspace_dir if omitted)."
      },
      "depth": {
        "type": "integer",
        "minimum": 1,
        "maximum": 10,
        "description": "Traversal depth from 1 to 10 (defaults to 1 = immediate children only)."
      }
    }
  }
  ```

* **Execution Rules:**
  * Formats sizes using binary units (`B`, `KB`, `MB`, `GB`).
  * Caps output at **1,000 entries**; appends a truncation notice if exceeded.
  * Sorts entries deterministically (directories first, then files, alphabetically within each group).
  * Empty directories return `=== Listing contents inside "<path>" (0 items; directory is empty) ===` rather than blank text.

* **Raw-Text Output Format:**

  ```text
  === Listing contents inside "relative/path/to/directory/" with sizes (4 items) ===
  [DIR] main/ # 1.5GB
  [FILE] app.ts # 2B
  [FILE] file.txt # 14KB
  [FILE] file.ts # 7MB
  ```

---

### 2.3 `glob_search`

* **LLM Tool Description (`description`):**
  > Find files and directories matching wildcard glob patterns (`*`, `**`, `?`, `[...]`) across the workspace while automatically respecting `.gitignore` and skipping build artifacts (`target/`, `node_modules/`, `.git/`). Use this tool to locate files by name or extension before reading them. Returns alphabetically sorted relative paths with `/` separators (default 100 matches, ceiling 1,000).

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "pattern": {
        "type": "string",
        "description": "Glob pattern supporting *, **, ?, and [...] syntax (e.g., '**/*.rs', 'src/**/*.tsx', '*.json')."
      },
      "path": {
        "type": "string",
        "description": "Base directory to search within (defaults to workspace_dir if omitted)."
      },
      "max_results": {
        "type": "integer",
        "minimum": 1,
        "maximum": 1000,
        "description": "Maximum number of matching paths to return (defaults to 100, ceiling 1000)."
      }
    },
    "required": ["pattern"]
  }
  ```

* **Execution Rules:**
  * Powered by `globset` and ripgrep's `ignore` walker (`WalkBuilder`).
  * Normalizes all path separators to `/` across Windows, macOS, and Linux, sorted alphabetically.
  * If 0 files match, returns `=== ("<pattern>") in <dir> (0 matches) ===` with a hint to broaden the pattern (e.g., `**/*<name>*`) or inspect root with `list_dir`.

* **Raw-Text Output Format:**

  ```text
  === ("**/*.rs") in /home/user/project (3 match(es)) ===
  src/lib.rs
  src/main.rs
  tests/integration_test.rs
  ```

---

### 2.4 `grep_search`

* **LLM Tool Description (`description`):**
  > Search file contents across one or multiple directories/files using full Rust regular expression syntax with `.gitignore` awareness, optional filename filters, and surrounding context lines. Prefer passing multiple targets in `paths` (e.g., `["src", "tests"]`) or an alternation regex (e.g., `foo|bar`) in a single call instead of running separate searches one directory or keyword at a time. Skips binary files and files larger than 10 MB; caps output at 100 matches by default.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "pattern": {
        "type": "string",
        "description": "Rust regular expression pattern to search for."
      },
      "paths": {
        "type": "array",
        "items": { "type": "string" },
        "minItems": 1,
        "description": "One or more file or directory paths to search (defaults to ['.'] / workspace_dir if omitted)."
      },
      "include": {
        "type": "string",
        "description": "Optional filename glob filter (e.g., '*.rs', '*.ts')."
      },
      "case_sensitive": {
        "type": "boolean",
        "description": "Whether regex matching is case-sensitive (defaults to true if omitted)."
      },
      "context_lines": {
        "type": "integer",
        "minimum": 0,
        "maximum": 10,
        "description": "Number of lines to include before and after each match (defaults to 2, max 10)."
      },
      "max_results": {
        "type": "integer",
        "minimum": 1,
        "maximum": 500,
        "description": "Maximum total matches returned (defaults to 100, max 500)."
      }
    },
    "required": ["pattern"]
  }
  ```

* **Execution & Error Rules:**
  * Invalid regex syntax returns `=== ERROR: Invalid Regex (grep_search) ===` with the exact syntax error and a hint to escape special regex characters (e.g., `\(`) or simplify the pattern.
  * Zero matches returns `=== 0 matches found for "<pattern>" in <paths> ===` with a hint to try `case_sensitive: false` or verify filenames with `glob_search`.

* **Raw-Text Output Format:**

  ```text
  === /home/user/project/src/main.rs (1 match) ===
  L10: fn main() {
  L11:     println!("Hello");

  Showing 1 match(es) across 1 file(s).
  ```

---

### 2.5 `write_file` (Batch Create, Overwrite & Append Tool)

Handles full-file creation, replacement, and appending with a shallow, non-conditional schema (every operation requires `path`, `mode`, and `content`). Surgical modifications to existing files live separately in `edit_file` (§2.6) so small models never confuse `content` with `edits`.

* **LLM Tool Description (`description`):**
  > Create new files, overwrite existing files, or append text to files atomically in a single call. Each entry in `operations` requires `path`, `mode`, and `content`:
  > * `"create"`: Create a brand-new file (auto-creating missing parent directories); fails safely if the file already exists.
  > * `"overwrite"`: Create a new file or completely replace an existing file's contents (auto-creating missing parent directories).
  > * `"append"`: Append `content` to the end of an existing file (or create it if missing).
  > Example: `{"operations": [{"path": "src/user.rs", "mode": "create", "content": "pub struct User;\n"}]}`.
  > Always batch multiple file writes into one `write_file` call instead of calling `write_file` repeatedly. Use `edit_file` instead when patching specific lines inside an existing file.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "operations": {
        "type": "array",
        "minItems": 1,
        "description": "One or more full-file write operations to execute in a single call.",
        "items": {
          "type": "object",
          "properties": {
            "path": {
              "type": "string",
              "description": "Relative or absolute target file path."
            },
            "mode": {
              "type": "string",
              "enum": ["create", "overwrite", "append"],
              "description": "'create' writes a new file (errors if it exists); 'overwrite' creates or replaces the full file; 'append' appends content to the end of the file."
            },
            "content": {
              "type": "string",
              "description": "Full text content to write or append."
            }
          },
          "required": ["path", "mode", "content"]
        }
      }
    },
    "required": ["operations"]
  }
  ```

* **Execution & Error Recovery Rules:**
  1. **Permission Pre-Check:** Every operation path is validated by `PermissionEvaluator` before execution.
  2. **Per-Operation Modes:**
     * `create`: If `path` already exists, fails that entry with `=== [FAILED] <path>: File already exists (<N> lines). Use edit_file to patch specific lines or write_file with mode="overwrite" to replace it. ===`.
     * `overwrite`: Creates missing parent directories (`create_dir_all`) and atomically writes `content` (`<target>.tmp-<uuid>` $\rightarrow$ `sync_all()` $\rightarrow$ `rename`).
     * `append`: Creates missing parent directories/file if absent, or reads existing UTF-8 content, appends `content` (inserting `\n` if existing content is non-empty and does not end with `\n`), and atomically writes the result.
  3. **Raw-Text Output:**

     ```text
     === Applied 2 of 2 write operation(s) ===
     [OK] src/models/user.rs (created: 48 lines, 1.4KB)
     [OK] src/models/mod.rs (appended: +2 lines, total 14 lines)
     ```

---

### 2.6 `edit_file` (Multi-Hunk Search-and-Replace Patch Tool)

Dedicated purely to surgical `old_string` $\rightarrow$ `new_string` replacements across one or multiple files in one call, using exact matching with a 6-pass fuzzy line-sequence fallback.

* **LLM Tool Description (`description`):**
  > Apply surgical `old_string` -> `new_string` search-and-replace edits to one or multiple existing files atomically in a single call. Include 2–3 lines of surrounding context in `old_string` so each edit matches uniquely. Always read the target file with `read_files` first, and batch all related file edits into a single `edit_file` call.
  > Example: `{"operations": [{"path": "src/lib.rs", "edits": [{"old_string": "let port = 3000;", "new_string": "let port = 8080;"}]}]}`.
  > Use `write_file` instead when creating a brand-new file or replacing an entire file.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "operations": {
        "type": "array",
        "minItems": 1,
        "description": "One or more file edit operations to execute in a single call.",
        "items": {
          "type": "object",
          "properties": {
            "path": {
              "type": "string",
              "description": "Relative or absolute path to an existing file."
            },
            "edits": {
              "type": "array",
              "minItems": 1,
              "description": "Sequential search-and-replace hunks to apply in order.",
              "items": {
                "type": "object",
                "properties": {
                  "old_string": {
                    "type": "string",
                    "description": "Exact or near-exact existing code block to locate (include 2–3 surrounding lines if needed to avoid ambiguity)."
                  },
                  "new_string": {
                    "type": "string",
                    "description": "Replacement text."
                  }
                },
                "required": ["old_string", "new_string"]
              }
            }
          },
          "required": ["path", "edits"]
        }
      }
    },
    "required": ["operations"]
  }
  ```

* **Execution & Matching Strategy:**
  1. **Permission Pre-Check:** Every operation path in `operations` is validated by `PermissionEvaluator` before execution.
  2. **Sequential Hunk Matching:** Executes `edits` sequentially against the in-memory file buffer so subsequent hunks can build upon earlier replacements:
     * **Step A — Exact Substring Match:** Checks byte-for-byte occurrences. If `count == 1`, replaces immediately; if `count > 1`, fails that hunk with an **Ambiguous Match** diagnostic listing all matching line numbers (`Matched 3 times at lines 18, 64, 112. Include 2-3 surrounding lines in old_string to target one site.`).
     * **Step B — 6-Pass Fuzzy Line Sequence Fallback** (when exact substring `count == 0`):
       * **Pass 1:** Exact line sequence match.
       * **Pass 2:** Trailing whitespace ignored (`rstrip`).
       * **Pass 3:** Leading & trailing whitespace ignored (`trim`).
       * **Pass 4:** Unicode punctuation normalized (em/en dashes, curly quotes, non-breaking spaces $\rightarrow$ ASCII).
       * **Pass 5:** Case-insensitive trimmed match.
       * **Pass 6:** Case-insensitive Unicode-normalized match.
       *(If any fuzzy pass matches $> 1$ sequence, fails with an Ambiguous Match diagnostic listing all matching line numbers.)*
  3. **Crash-Safe Atomic Disk Writes:** Every modified file is written to `<target>.tmp-<uuid>`, flushed with `sync_all()`, and atomically renamed onto `<target>`. If $M > 0$ hunks succeed and $N > 0$ fail, all $M$ matching hunks are atomically committed to disk while failed hunks report structured raw-text diagnostics for targeted retry; if $0$ hunks match, disk remains unmodified.
  4. **Missing File / Missing Match Hints:** If `path` does not exist, reports the resolved path plus closest filename matches (`Did you mean: ...?`) or advises `write_file` with `mode="create"` for new files.

* **Raw-Text Output Formats & Error Matrix:**

  | Condition | `is_error` | Disk Modified | Raw-Text Output |
  | :--- | :--- | :--- | :--- |
  | All operations and all hunks succeed | `false` | Yes | Summary header + `[OK]` block per file/hunk |
  | Partial success (some files/hunks succeed, $\ge 1$ fails) | `true` | Yes (for succeeded files/hunks) | Partial banner + `[OK]` entries + `[FAILED]` entries with failed `old_string` & recovery hint |
  | Total failure ($0$ files/hunks applied) | `true` | No | Failure banner (`disk unmodified`) + `[FAILED]` diagnostics & recovery hint |

  * **Multi-File Batch Success Example:**

    ```text
    === Applied 2 of 2 edit operation(s) ===
    [OK] src/lib.rs (patched: 2 of 2 hunks applied)
      - Hunk 1 (L14-L18): Applied (exact match)
      - Hunk 2 (L42-L47): Applied (fuzzy pass 2: rstrip)
    [OK] src/config.rs (patched: 1 of 1 hunk applied)
      - Hunk 1 (L8-L11): Applied (exact match)
    ```

  * **Partial Failure Example:**

    ```text
    === Partially applied 1 of 2 edit operation(s); 1 failed ===
    [OK] src/config.rs (patched: 1 of 1 hunk applied)
    [FAILED] src/lib.rs (patched: 1 of 2 hunks applied; 1 failed)
      - [OK] Hunk 1 (L14-L18): Applied (exact match)
      - [FAILED] Hunk 2: old_string not found in src/lib.rs (118 lines). Re-read the target line range with `read_files` and retry.
      --- Failed old_string ---
      missing_line
    ```

---

### 2.7 `view_media`

* **LLM Tool Description (`description`):**
  > Load one or more image (`.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`) or video (`.mp4`, `.webm`, `.mov`) files from disk into your multimodal visual context when inspecting UI screenshots, diagrams, or recordings. Batch multiple media files into a single `view_media` call (up to 5 files, max 20 MB each). Only works when the active model supports vision/video input.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "paths": {
        "type": "array",
        "items": { "type": "string" },
        "minItems": 1,
        "maxItems": 5,
        "description": "One or more paths to supported image or video files (up to 5 per call)."
      }
    },
    "required": ["paths"]
  }
  ```

* **Execution & Multimodal Adapter Rules:**
  1. **Capability Check:** Verifies that the active provider/model supports image/video input; fails fast with `is_error: true` (`=== ERROR: Unsupported Capability (view_media) ===\nActive model '<model>' does not support image/video input. Use text-based inspection tools or ask the user to switch to a vision-capable model.`) if unsupported.
  2. **Validation & Text-File Redirect:** Enforces supported MIME types (`image/png`, `image/jpeg`, `image/webp`, `image/gif`, `video/mp4`, `video/webm`, `video/quicktime`) and a **20 MB per-file** ceiling. If given a UTF-8 text file, returns `=== ERROR: Invalid Media Type (view_media) ===` instructing the model to use `read_files` instead.
  3. **Wire Attachment:** Emits the raw-text confirmation header inside `ToolResult.content` and attaches the binary payload into the provider adapter's next turn (inline inside `tool_result` for Anthropic/Gemini, or paired immediately in the following `user` media turn for OpenAI Chat Completions).

* **Raw-Text Output Format:**

  ```text
  === Loaded 2 media file(s) ===
  [OK] screenshots/ui_bug.png (image/png, 246KB)
  [OK] screenshots/expected.png (image/png, 198KB)
  ```

---

## 3. Global Tools (`global_tools` — `crates/operon-rs`)

Global tools do not take workspace directory paths and are evaluated under `profiles[role].global_tools` (except `todo_*` and `ask_question`, which are exempt built-ins).

### 3.1 `run_command`

* **LLM Tool Description (`description`):**
  > Execute a non-interactive shell command in a stateless subprocess (runs in `workspace_dir` if set, otherwise `~/.operon/workspace`). Returns exit code, duration, and merged `stdout` + `stderr` capped at 10,000 characters. Use this for running builds, tests, git commands, linters, or deleting files (`rm` / `del`) since there is no dedicated file-deletion tool. Chain dependent commands with `&&` in a single call where appropriate instead of making many tiny sequential calls.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "command": {
        "type": "string",
        "description": "Shell command to execute (runs via `sh -c` on Unix or `cmd /C` on Windows)."
      },
      "timeout_secs": {
        "type": "integer",
        "minimum": 1,
        "maximum": 300,
        "description": "Optional timeout in seconds (defaults to 30s if omitted, maximum 300s)."
      }
    },
    "required": ["command"]
  }
  ```

* **Execution Rules:**
  * Sets `CI=true`, `GIT_TERMINAL_PROMPT=0`, and `NO_COLOR=1` to prevent interactive hangs or ANSI escape noise.
  * Terminates the subprocess cleanly on timeout; caps merged `stdout` + `stderr` at **10,000 characters** (retaining head + tail with `[... output truncated at 10,000 characters ...]`).
  * Sets `is_error: true` when `exit_code != 0` or on timeout, reporting working directory (`cwd`), exit code (or timeout limit), captured output, and a hint to split long commands or pass non-interactive flags if timed out.
  * If `exit_code == 0` and output is empty, returns `=== Command exited with code 0 (duration: <ms>ms) | (no stdout/stderr output) ===`.

* **Raw-Text Output Format:**

  ```text
  === Command exited with code 0 (duration: 412ms) ===
  running 4 tests
  test storage::tests::atomic_write ... ok
  test result: ok. 4 passed; 0 failed
  ```

---

### 3.2 `web_search`

* **LLM Tool Description (`description`):**
  > Search the live web via DuckDuckGo (zero API key required) and return ranked results with titles, URLs, and snippets. Use focused, high-signal search queries. In AI Research mode, results are automatically registered into the session source list with `[1]`, `[2]` indices that you can cite inline as `[[1]]`, `[[2]]` or inspect deeply with `web_fetch`.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "query": {
        "type": "string",
        "description": "Search query string."
      },
      "max_results": {
        "type": "integer",
        "minimum": 1,
        "maximum": 15,
        "description": "Maximum number of search results to return (defaults to 8 if omitted, ceiling 15)."
      }
    },
    "required": ["query"]
  }
  ```

* **Raw-Text Output Format:**

  ```text
  === Web Search: "Tauri v2 Android IPC" (3 results) ===
  [1] Inter-Process Communication | Tauri v2
  URL: https://v2.tauri.app/concept/inter-process-communication/
  Snippet: Tauri uses asynchronous message passing between the WebView frontend and the Rust core...

  [2] Calling Rust from the Frontend | Tauri v2
  URL: https://v2.tauri.app/develop/calling-rust/
  Snippet: Commands are defined in Rust with #[tauri::command] and invoked asynchronously...
  ```

---

### 3.3 `web_fetch`

* **LLM Tool Description (`description`):**
  > Fetch an HTTP or HTTPS URL and extract its main readable content as clean Markdown (stripping navigation bars, ads, scripts, and boilerplate). Use this after `web_search` or on user-provided URLs to verify primary documentation, specifications, or articles in full.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "url": {
        "type": "string",
        "description": "HTTP or HTTPS URL to fetch."
      },
      "max_chars": {
        "type": "integer",
        "minimum": 1000,
        "maximum": 50000,
        "description": "Maximum Markdown characters to return (defaults to 15,000 if omitted, max 50,000)."
      }
    },
    "required": ["url"]
  }
  ```

* **Execution Rules:**
  * Rejects non-HTTP(S) schemes (`file://`, `ftp://`, etc.) and loopback/link-local SSRF targets (`127.0.0.1`, `localhost`, `169.254.0.0/16`, `::1`).
  * Converts HTML into clean Markdown (preserving headings, lists, links, tables, and fenced code blocks) and truncates cleanly at `max_chars`.

* **Raw-Text Output Format:**

  ```text
  === Fetched [1]: Inter-Process Communication | Tauri v2 (https://v2.tauri.app/concept/inter-process-communication/) ===
  # Inter-Process Communication

  Tauri uses asynchronous message passing between the WebView frontend and the Rust core...
  ```

---

### 3.4 Persistent Memory Tools (`memory_*`)

All `memory_*` tools resolve paths strictly inside `~/.operon/memory/`. Any path traversal (`..`) or subdirectory path is rejected immediately.

1. **`memory_list`**
   * **LLM Tool Description (`description`):**
     > List all persistent Markdown memory files (`SOUL.md`, `MEMORY.md`, and `<topic>.md` notes) available in Operon's persistent memory store along with their file sizes.
   * **Input Schema:** `{ "type": "object", "properties": {} }`
   * **Raw-Text Output:**

     ```text
     === Memory Files (3 items) ===
     [FILE] SOUL.md # 1.4KB
     [FILE] MEMORY.md # 3.8KB
     [FILE] project-operon.md # 2.1KB
     ```

2. **`memory_read`**
   * **LLM Tool Description (`description`):**
     > Read one or multiple Markdown files from Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`) in a single call. Supports targeted `#start-end` and `#start-EOF` line suffixes just like `read_files`. Prefer reading multiple memory files together in one call.
   * **Input Schema:**

     ```json
     {
       "type": "object",
       "properties": {
         "paths": {
           "type": "array",
           "items": { "type": "string" },
           "minItems": 1,
           "description": "One or more memory filenames (e.g., ['MEMORY.md', 'project-operon.md#1-50'])."
         }
       },
       "required": ["paths"]
     }
     ```

   * **Raw-Text Output:** Identical `=== <file> | Line <start> to <end> ===` format as `read_files`.

3. **`memory_search`**
   * **LLM Tool Description (`description`):**
     > Search across all Markdown files in Operon's persistent memory store using regex or keyword patterns (powered by Operon's internal `grep_search` engine). Use this to recall user preferences, project facts, or past notes before asking the user to repeat themselves.
   * **Input Schema:**

     ```json
     {
       "type": "object",
       "properties": {
         "pattern": { "type": "string", "description": "Regex or text pattern to search across memory Markdown files." },
         "case_sensitive": { "type": "boolean", "description": "Whether matching is case-sensitive (defaults to false if omitted)." },
         "context_lines": { "type": "integer", "minimum": 0, "maximum": 10, "description": "Context lines before and after each match (defaults to 2 if omitted, max 10)." }
       },
       "required": ["pattern"]
     }
     ```

   * **Raw-Text Output:** Standard `=== <file> (N match) ===` grouped raw-text format from `grep_search`.

4. **`memory_write`**
   * **LLM Tool Description (`description`):**
     > Create, overwrite, or append to one or multiple Markdown files in Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`) in a single call. Each operation requires `file`, `mode`, and `content`. Batch multiple memory writes together into `operations`. Use `memory_edit` instead when patching specific lines inside an existing memory file.
   * **Input Schema:**

     ```json
     {
       "type": "object",
       "properties": {
         "operations": {
           "type": "array",
           "minItems": 1,
           "description": "One or more memory write operations to execute together.",
           "items": {
             "type": "object",
             "properties": {
               "file": {
                 "type": "string",
                 "description": "Target Markdown filename inside ~/.operon/memory/ (e.g., 'MEMORY.md', 'SOUL.md', or 'rust-notes.md')."
               },
               "mode": {
                 "type": "string",
                 "enum": ["append", "create", "overwrite"],
                 "description": "'append' adds content to the end (creating <topic>.md if absent); 'create' creates a new <topic>.md (errors if exists); 'overwrite' replaces the full file."
               },
               "content": {
                 "type": "string",
                 "description": "Markdown content to write or append."
               }
             },
             "required": ["file", "mode", "content"]
           }
         }
       },
       "required": ["operations"]
     }
     ```

   * **Raw-Text Output:**

     ```text
     === Wrote 2 memory file(s) ===
     [OK] MEMORY.md (appended: +4 lines, total 94 lines)
     [OK] project-operon.md (created: 18 lines, 620B)
     ```

5. **`memory_edit`**
   * **LLM Tool Description (`description`):**
     > Apply surgical `old_string` -> `new_string` search-and-replace edits to one or multiple existing Markdown files in Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`). Read the file with `memory_read` first. Use `memory_write` to create, append to, or replace whole memory files.
   * **Input Schema:**

     ```json
     {
       "type": "object",
       "properties": {
         "operations": {
           "type": "array",
           "minItems": 1,
           "description": "One or more memory edit operations to execute together.",
           "items": {
             "type": "object",
             "properties": {
               "file": {
                 "type": "string",
                 "description": "Existing Markdown filename inside ~/.operon/memory/ (e.g., 'MEMORY.md', 'SOUL.md', or 'rust-notes.md')."
               },
               "edits": {
                 "type": "array",
                 "minItems": 1,
                 "description": "Sequential search-and-replace hunks.",
                 "items": {
                   "type": "object",
                   "properties": {
                     "old_string": { "type": "string", "description": "Existing text block to replace." },
                     "new_string": { "type": "string", "description": "Replacement text." }
                   },
                   "required": ["old_string", "new_string"]
                 }
               }
             },
             "required": ["file", "edits"]
           }
         }
       },
       "required": ["operations"]
     }
     ```

   * **Raw-Text Output:**

     ```text
     === Edited 1 memory file(s) ===
     [OK] MEMORY.md (patched: 1 of 1 hunk applied)
     ```

6. **`memory_delete`**
   * **LLM Tool Description (`description`):**
     > Delete an obsolete `<topic>.md` file from Operon's persistent memory store. Core files `SOUL.md` and `MEMORY.md` are protected and cannot be deleted (use `memory_write` or `memory_edit` to update or clear them instead).
   * **Input Schema:**

     ```json
     {
       "type": "object",
       "properties": {
         "file": {
           "type": "string",
           "description": "Topic Markdown filename to delete (e.g., 'old-notes.md')."
         }
       },
       "required": ["file"]
     }
     ```

   * **Raw-Text Output:** `=== Deleted memory/old-notes.md ===` (or `is_error: true` if `SOUL.md` / `MEMORY.md` is targeted).

---

### 3.5 `subagent`

* **LLM Tool Description (`description`):**
  > Delegate a self-contained investigation or subtask to an isolated child worker agent (`sub_<ULID>.json`) that runs with its own clean context window while inheriting your workspace directory and permission rules. Use this to parallelize or isolate noisy exploratory searches so your main context window stays focused. Provide complete, self-contained instructions in `task` because the subagent cannot see your prior chat history.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "task": {
        "type": "string",
        "description": "Complete, self-contained instructions, target paths, and expected output format for the subagent."
      },
      "title": {
        "type": "string",
        "description": "Optional short label displayed on the UI subagent execution card."
      }
    },
    "required": ["task"]
  }
  ```

* **Execution & Raw-Text Output:**
  * Inherits `initial_snapshot`, `workspace_dir`, and `PermissionEvaluator` rules from the parent session (with `subagent` stripped from `loaded_tools` to prevent nested recursion).
  * Persists to `~/.operon/sessions/.../<parent-session-id>/sub_<ULID>.json` and returns the subagent's distilled final response:

    ```text
    === Subagent Completed (sub_01J9X9B9C8D7E6F5G4H3J2K1M0) ===
    <final assistant response text from subagent>
    ```

---

### 3.6 Session Todo Tools (`todo_create`, `todo_update`, `todo_list`)

Manages the live `session.todos` array persisted at the top level of `<session-id>.json`.

1. **`todo_create`**
   * **LLM Tool Description (`description`):**
     > Add one or more actionable task items to the current session's persistent todo checklist. Always pass all initial plan steps together in a single `items` array instead of calling `todo_create` once per item.
   * **Input Schema:**

     ```json
     {
       "type": "object",
       "properties": {
         "items": {
           "type": "array",
           "items": { "type": "string" },
           "minItems": 1,
           "description": "One or more task descriptions to append to the session todo list."
         }
       },
       "required": ["items"]
     }
     ```

2. **`todo_update`**
   * **LLM Tool Description (`description`):**
     > Update the `status` (`"pending"`, `"in_progress"`, or `"completed"`) and/or `content` of one or multiple existing todo items in a single call. Prefer batching multiple status transitions (e.g., marking `todo_01` `"completed"` and `todo_02` `"in_progress"` simultaneously) in one `updates` array.
   * **Input Schema:**

     ```json
     {
       "type": "object",
       "properties": {
         "updates": {
           "type": "array",
           "minItems": 1,
           "items": {
             "type": "object",
             "properties": {
               "id": { "type": "string", "description": "Todo ID (e.g., 'todo_01')." },
               "status": {
                 "type": "string",
                 "enum": ["pending", "in_progress", "completed"]
               },
               "content": { "type": "string", "description": "Optional updated task description." }
             },
             "required": ["id"]
           }
         }
       },
       "required": ["updates"]
     }
     ```

3. **`todo_list`**
   * **LLM Tool Description (`description`):**
     > Retrieve the current session's todo checklist with item IDs and completion statuses.
   * **Input Schema:** `{ "type": "object", "properties": {} }`

* **Unified Raw-Text Output Format (Returned by all three `todo_*` tools):**

  ```text
  === Session Todos (3 items) ===
  [x] todo_01: Inspect Cargo.toml and existing storage types (completed)
  [~] todo_02: Implement raw-text tool formatters (in_progress)
  [ ] todo_03: Run cargo test across workspace (pending)
  ```

---

### 3.7 `ask_question`

* **LLM Tool Description (`description`):**
  > Pause execution and ask the user a structured clarification question when requirements are ambiguous, destructive, or have multiple valid approaches. Provide 2–5 concise, distinct `options` whenever possible (do NOT include an `"Other"` item in `options`—the UI automatically adds a free-text `"Other (type your answer)"` input at the bottom). Always available in both Work and AI Research modes.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "question": {
        "type": "string",
        "description": "Clear, concise question for the user."
      },
      "options": {
        "type": "array",
        "items": { "type": "string" },
        "description": "Optional list of 2–5 distinct choices (omit 'Other'; the UI appends a free-text 'Other' input automatically)."
      }
    },
    "required": ["question"]
  }
  ```

* **UI Rendering & Raw-Text Output Format:**
  * The UI renders selectable options plus an automatic `"Other (type your answer)"` field:

    ```text
    Which approach should I use?

    ○ Use approach A (faster)
    ○ Use approach B (more robust)
    ○ Mix both approaches
    ○ Other (type your answer): _________
    ```

  * Once answered, the turn resumes with:

    ```text
    === User Answer ===
    Question: Which approach should I use?
    Selected: Use approach B (more robust)
    ```

---

### 3.8 `create_plan` (Turn-Scoped `/plan` Session Tool)

Only injected into the active turn's tool list when the user triggers `/plan` (Plan mode) in Work/Connector sessions (`tools_enabled == true`). Omitted on subsequent normal turns, where the model uses the returned `.operon/` path from `tool_result` with standard `fs_tools` to update the plan and write `SUMMARY.md`.

* **LLM Tool Description (`description`):**
  > Create a structured Markdown execution plan inside the active workspace's `.operon/` folder (`<workspace_dir>/.operon/<filename>.md`). Provide `content` with the full Markdown plan and an optional short `title` (used as the sanitized `.md` filename; defaults to `PLAN.md` if omitted). After creating the plan, add `.operon/` to `.gitignore` (if in a git repository) and proceed with your tasks.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "title": {
        "type": "string",
        "description": "Optional short plan title converted to a sanitized '<title>.md' filename inside '.operon/' (defaults to 'PLAN.md' if omitted)."
      },
      "content": {
        "type": "string",
        "description": "Full structured Markdown plan content."
      }
    },
    "required": ["content"]
  }
  ```

* **Execution & Raw-Text Output:**
  * Resolves `<workspace_dir>/.operon/` (falling back to `~/.operon/workspace/.operon/` when `workspace_dir` is `null`), creates `.operon/` if missing, sanitizes `title` (rejecting traversal/separators; falling back to `PLAN.md`), and writes the file atomically (`.tmp-<uuid>` $\rightarrow$ `sync_all()` $\rightarrow$ `rename`).
  * Returns:

    ```text
    === Plan Created ===
    Path: <resolved_workspace_dir>/.operon/<filename>.md
    Note: Please ensure `.operon/` is added to `.gitignore` if this workspace is a git repository, then continue with your tasks. Use standard filesystem tools (`read_files`, `edit_file`, `write_file`) to update this plan or write `SUMMARY.md` inside `.operon/` on subsequent turns.
    ```

### 3.9 On-Demand MCP Session Tools (`session_tools::mcp`)

In Work and allowlisted Connector sessions (`tools_enabled == true`), Operon exposes two built-in tools for discovering installed MCP servers and loading their tools on demand. The initial tool list contains only the two built-in MCP tool schemas. Each external server's tool definitions enter the model context only when that server is selected.

#### `list_mcp`

* **LLM Tool Description (`description`):**
  > List available MCP servers with a short description of each. Use the server ID with `load_mcp_tools` to load the tools you need.
* **Input Schema:** `{"type":"object","properties":{},"additionalProperties":false}`.
* **Execution & Raw-Text Output:** Lists enabled, configured servers available to the session. Each row contains the configured server ID and a short, server-provided description when available. Servers without a description appear by ID alone. The catalog omits tool names and schemas, and discovery does not require `tools/list` on every server.

#### `load_mcp_tools`

* **LLM Tool Description (`description`):**
  > Load the available tools for one MCP server by its configured server ID. Use `list_mcp` to find a server for the task.
* **Input Schema:** `{"type":"object","properties":{"server_id":{"type":"string"}},"required":["server_id"],"additionalProperties":false}`.
* **Execution & Raw-Text Output:**
  * Resolves the selected server and obtains its tool definitions via `tools/list`. Applies [MCP tool permissions](PERMISSION-and-TOOLS.md#mcp-connectors-mcp_tools) before registering eligible descriptions and input schemas. Work remembers the selection for future prompts in the same session.
  * Returns a short summary naming the loaded tools. Repeated loads of the same server in a turn do not duplicate definitions. An unknown, disabled, or unreachable server returns an actionable error without changing the active tool list.
  * Uses `mcp__<mcp_name>__<tool_name>` as the model-facing identifier. The configured server ID supplies `<mcp_name>`, so two instances of the same server can expose the same tool without a collision. The registry preserves the original server ID and tool name for permission checks and dispatches the original tool name to that server through `tools/call`.
  * The Work input panel's [MCP slash commands](ui/INPUT-PANEL.md#34-mcp-slash-commands) use the same loading path before the turn's first model request.

---

## 4. Browser Tools (`browser_tools`, `crates/operon-rs`)

Shared by **Operon for Chrome** (`host == "chrome"`) and **Operon Work** on Desktop (`host == "desktop"`, `vscode`, etc.) through the `BrowserHost` trait in `crates/operon-rs`. All 6 tools use stable snapshot element references (`[e1]`, `[e2]`, ...) rather than brittle CSS selectors and return pure raw text.

### 4.1 `browser_tabs`

* **LLM Tool Description (`description`):**
  > Inspect or manage open browser tabs (`"list"`, `"switch"`, `"open"`, or `"close"`). Always call `"list"` first before switching to or closing an unfamiliar tab ID. For `"open"`, pass an HTTP(S) `url`; for `"switch"` or `"close"`, pass the numeric `tab_id` returned by `"list"`.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "action": {
        "type": "string",
        "enum": ["list", "switch", "open", "close"],
        "description": "Tab action to perform."
      },
      "tab_id": {
        "type": "integer",
        "description": "Target tab ID (required for 'switch' and 'close')."
      },
      "url": {
        "type": "string",
        "description": "HTTP or HTTPS URL to open in a new tab (used when action='open')."
      }
    },
    "required": ["action"]
  }
  ```

* **Raw-Text Output Format:**

  ```text
  === Open Browser Tabs (3 tabs; active: 104) ===
  * [104] (active) Operon Architecture — Google Docs | https://docs.google.com/...
    [108] Rust crates.io | https://crates.io/
    [112] GitHub Pull Requests | https://github.com/...
  ```

---

### 4.2 `browser_navigate`

* **LLM Tool Description (`description`):**
  > Navigate the active (or specified) browser tab to an HTTP or HTTPS URL, or trigger browser history navigation (`"back"`, `"forward"`, `"reload"`). Waits briefly for the page DOM to settle before returning the updated URL and title. Call `browser_snapshot` afterward to inspect the new page content and element refs.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "action": {
        "type": "string",
        "enum": ["goto", "back", "forward", "reload"],
        "description": "Navigation mode ('goto' requires `url`)."
      },
      "url": {
        "type": "string",
        "description": "Target HTTP or HTTPS URL when action='goto'."
      },
      "tab_id": {
        "type": "integer",
        "description": "Optional target tab ID (defaults to the active tab if omitted)."
      }
    },
    "required": ["action"]
  }
  ```

* **Execution Rules:**
  * Allows `http://` and `https://` URLs only; rejects `file://`, `chrome://`, `javascript:`, and `data:` schemes with `=== ERROR: Invalid URL (browser_navigate) ===`.
  * Invalidates cached element refs (`[eN]`) for that tab after navigation.

* **Raw-Text Output Format:**

  ```text
  === Navigated Tab 104 ===
  Title: Rust Book — Ownership
  URL: https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html
  Status: loaded (refs cleared; call browser_snapshot to inspect elements)
  ```

---

### 4.3 `browser_snapshot`

* **LLM Tool Description (`description`):**
  > Capture the current page's readable text content and interactive accessibility tree with short element references (`[e1]`, `[e2]`, ...). Always call this before `browser_click` or `browser_fill` so you have up-to-date element refs. Set `include_screenshot: true` only when visual layout inspection is required and the active model supports vision.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "tab_id": {
        "type": "integer",
        "description": "Optional target tab ID (defaults to the active tab if omitted)."
      },
      "max_chars": {
        "type": "integer",
        "minimum": 1000,
        "maximum": 50000,
        "description": "Maximum characters of page text and tree output (defaults to 15,000 if omitted, max 50,000)."
      },
      "include_screenshot": {
        "type": "boolean",
        "description": "Whether to attach a viewport PNG screenshot for vision-capable models (defaults to false if omitted)."
      }
    }
  }
  ```

* **Execution Rules:**
  * Assigns deterministic per-snapshot interactive refs (`[e1]..[eN]`) mapped internally in `BrowserHost` to DOM/AXNode handles.
  * When `include_screenshot: true` is passed on a non-vision model, falls back gracefully with a note in the banner rather than failing the text snapshot.

* **Raw-Text Output Format:**

  ```text
  === Browser Snapshot (Tab 104: Apply — Senior Rust Engineer) ===
  URL: https://jobs.example.com/apply/42
  --- Interactive Elements ---
  [e1] textbox "Full Name" (required, value="")
  [e2] textbox "Email" (required, value="")
  [e3] combobox "Location" (options: ["Remote", "San Francisco", "London"])
  [e4] checkbox "I agree to terms" (checked=false)
  [e5] button "Submit Application"
  --- Page Text ---
  Senior Rust Engineer — Full-time...
  ```

---

### 4.4 `browser_click`

* **LLM Tool Description (`description`):**
  > Click, focus, or toggle an interactive browser element using its `[eN]` reference from the latest `browser_snapshot` (e.g., `"e5"`). Optionally set `press_enter: true` to submit immediately after focusing/activating. Re-run `browser_snapshot` if the click triggers a navigation or DOM change.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "ref": {
        "type": "string",
        "description": "Element reference ID from the latest browser_snapshot (e.g., 'e5')."
      },
      "tab_id": {
        "type": "integer",
        "description": "Optional target tab ID (defaults to the active tab if omitted)."
      },
      "press_enter": {
        "type": "boolean",
        "description": "Whether to send an Enter key press after clicking (defaults to false if omitted)."
      }
    },
    "required": ["ref"]
  }
  ```

* **Execution Rules:**
  * If `ref` is stale or unknown (page navigated or element detached), fails with `=== ERROR: Stale Element Ref (browser_click) ===` instructing the model to re-run `browser_snapshot`.

* **Raw-Text Output Format:**

  ```text
  === Clicked [e5] button "Submit Application" (Tab 104) ===
  Current URL: https://jobs.example.com/apply/42/confirmation
  ```

---

### 4.5 `browser_fill`

* **LLM Tool Description (`description`):**
  > Fill one or multiple form inputs, textareas, or select dropdowns in a single batch call using `[eN]` element refs from the latest `browser_snapshot`. Always batch all related form fields together in `fields` instead of calling `browser_fill` one input at a time. Supports Owner autofill values injected from `config/profile.json`.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "fields": {
        "type": "array",
        "minItems": 1,
        "description": "One or more form field updates to apply sequentially.",
        "items": {
          "type": "object",
          "properties": {
            "ref": {
              "type": "string",
              "description": "Element reference ID from browser_snapshot (e.g., 'e1')."
            },
            "value": {
              "type": "string",
              "description": "Text to enter or option label/value to select."
            }
          },
          "required": ["ref", "value"]
        }
      },
      "tab_id": {
        "type": "integer",
        "description": "Optional target tab ID (defaults to the active tab if omitted)."
      }
    },
    "required": ["fields"]
  }
  ```

* **Execution Rules:**
  * Dispatches proper input/change events per field (so React/Vue/controlled inputs update state cleanly).
  * Reports per-field `[OK]` / `[FAILED]` status without aborting earlier successful fields; never logs sensitive filled values back in verbose echoes beyond a short confirmation length/prefix when appropriate.

* **Raw-Text Output Format:**

  ```text
  === Filled 3 of 3 field(s) (Tab 104) ===
  [OK] [e1] textbox "Full Name"
  [OK] [e2] textbox "Email"
  [OK] [e3] combobox "Location" -> "Remote"
  ```

---

### 4.6 `browser_scroll`

* **LLM Tool Description (`description`):**
  > Scroll the active browser viewport (or a specific scrollable element ref) `"up"`, `"down"`, `"top"`, or `"bottom"` to reveal additional content or trigger lazy-loaded sections.

* **Input Schema:**

  ```json
  {
    "type": "object",
    "properties": {
      "direction": {
        "type": "string",
        "enum": ["up", "down", "top", "bottom"],
        "description": "Scroll direction."
      },
      "ref": {
        "type": "string",
        "description": "Optional scrollable container ref from browser_snapshot (scrolls the main page if omitted)."
      },
      "tab_id": {
        "type": "integer",
        "description": "Optional target tab ID (defaults to the active tab if omitted)."
      }
    },
    "required": ["direction"]
  }
  ```

* **Raw-Text Output Format:**

  ```text
  === Scrolled down on Tab 104 ===
  Viewport offset: y=840px / scrollHeight=3120px
  ```

---

## 5. Grounded AI Research Pipeline (`crates/operon-rs`)

Operon AI Research (`mode == "research"`, `res_<ULID>`) runs inside `crates/operon-rs` completely isolated at runtime from `fs_tools`, `browser_tools`, `run_command`, `memory_write`, `memory_edit`, `subagent`, and MCP servers, exposing only `web_search`, `web_fetch`, and `ask_question`.

### 5.1 Search-Fetch-Synthesize Loop

```text
User Research Query
       │
       ▼
[1. Search Phase (`web_search`)]
       │  • Queries DuckDuckGo (zero API key)
       │  • Normalizes & deduplicates URLs against `session.sources`
       │  • Assigns sequential session-wide indices `[1]`, `[2]`, `[3]`, ...
       │  • Persists new entries into `session.sources` & returns raw-text results
       ▼
[2. Deep Verification Phase (`web_fetch`, optional)]
       │  • Model fetches primary docs/articles from search results for full context
       │  • Strips boilerplate -> clean Markdown; sets `fetched_full_text = true`
       │    on matching `session.sources` entry
       ▼
[3. Grounded Synthesis & Citation Extraction]
       │  • Model writes structured Markdown citing facts inline as `[[1]]`, `[[2]]`
       │  • `operon-rs` parses all `[[n]]` tokens, validates `1 <= n <= sources.len()`,
       │    and records `cited_source_indices` on the assistant message
       ▼
[4. UI Rendering (`apps/ui/`)]
          • Converts valid `[[n]]` markers into interactive superscript citation pills
          • Renders bottom/drawer Source Cards from `session.sources`
```

### 5.2 Session-Wide Source Registry & Deduplication Rules

1. **Sequential Global Indexing:** Within a single `res_<ULID>` session, source numbers start at `1` and increment monotonically across follow-up turns (`[1]..[8]` on Turn 1, `[9]..[14]` on Turn 2).
2. **URL Normalization & Deduplication:**
   * Normalizes each result URL (lowercasing scheme/host, stripping trailing slashes and `utm_*` tracking parameters).
   * If the normalized URL already exists in `session.sources` at `existing.index`, `web_search` reuses `[existing.index]` instead of creating a duplicate entry.
3. **Metadata Extraction:** For each new source, `operon-rs` populates `index`, `url`, `domain` (without `www.`), `title`, `snippet`, `favicon_url` (`https://<domain>/favicon.ico`), and `fetched_full_text` (`false` until fetched via `web_fetch`).
4. **`web_fetch` on Unsearched URLs:** If `web_fetch` is called on a URL not yet in `session.sources`, `operon-rs` registers it with the next sequential index (`sources.len() + 1`, `fetched_full_text: true`) and includes `[n]` in the `=== Fetched [n]: <Title> (<URL>) ===` header so the model can cite it with `[[n]]`.
5. **Citation Validation:** Before finalizing the assistant turn, `operon-rs` scans the Markdown text (outside fenced code blocks) for `\[\[(\d+)\]\]`:
   * Valid indices (`1..=sources.len()`) are deduplicated in order of appearance into `message.cited_source_indices`.
   * Out-of-range hallucinated markers (e.g., `[[99]]` when only `12` sources exist) are stripped cleanly before persisting so the UI never renders broken citation pills.
