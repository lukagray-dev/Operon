# Settings Panel Specification (`docs/ui/SETTINGS.md`)

> Cross-surface Settings UI specification for **Operon** (`desktop`, `mobile`, `vscode`, and `chrome`), covering host presentation, navigation shell, OS-native directory picking, JSON-RPC contracts, and every category page.

---

## 1. Cross-Surface Host Presentation

Operon serves a single static TypeScript + HTML/CSS frontend (`apps/ui/src/`) whose Settings Panel adapts dynamically via `<html data-host="...">` and `<html data-view="...">`:

| Surface | `data-host` | Trigger Action | Presentation Mode |
| :--- | :--- | :--- | :--- |
| **Desktop** | `desktop` | `#btn-sidebar-settings`, `#btn-sidebar-connectors` | In-app Liquid Glass modal overlay (`85%` viewport width/height, `max-width: 1100px`, `max-height: 760px`) |
| **Mobile** | `mobile` | Sidebar footer / drawer buttons | Full-viewport modal with 2-step mobile drill-down (`categories` index -> `detail` view with `<- Settings` back pill) |
| **VS Code** | `vscode` | Left sidebar triggers -> `shell.open_settings` | Dedicated VS Code Editor-area `WebviewPanel` (`index.html?host=vscode&view=settings&tab=<id>`) with host chrome hidden |
| **Chrome** | `chrome` | Left sidebar triggers -> `shell.open_settings` | Dedicated browser extension tab (`index.html?host=chrome&view=settings&tab=<id>`) with `100%` viewport shell |

- Clicking `#btn-sidebar-settings` in [sidebar.ts](../../apps/ui/src/ts/left-sidebar/sidebar.ts) opens Settings (`"general"` by default on Desktop/Mobile, or delegates via `shell.open_settings` on VS Code/Chrome).
- Clicking `#btn-sidebar-connectors` in [sidebar.ts](../../apps/ui/src/ts/left-sidebar/sidebar.ts) opens Settings directly to the **Connectors** page (`tab = "connectors"`).
- On VS Code and Chrome, [detectInitialSettingsTab](../../apps/ui/src/ts/shared/host.ts) resolves `?tab=connectors` (as well as legacy `?tab=channels`) to the `"connectors"` panel ID so deep-links work seamlessly.

---

## 2. Folder & File Layout

```text
apps/ui/src/
├── css/settings/
│   ├── settings.css                    # Modal overlay, topbar, red close button, shared controls
│   ├── left-sidebar/
│   │   └── sidebar.css                 # Category navigation rail, search box, Desktop-only badges
│   └── main-content/
│       ├── panels.css                  # Shared layout helpers across main-content pages
│       ├── general.css                 # Google account card, sync controls, autofill KV list
│       ├── appearance.css              # Code/table theme grids, font sample cards, 60fps orbs
│       ├── models.css                  # Provider list, discovery results, brand SVG classes
│       ├── permissions.css             # Expandable tool groups, allowlist dirs, 3-state Allow/Ask/Deny
│       ├── connectors.css              # MCP connector cards, stdio/HTTP forms, inbound allowlist chips
│       ├── memory.css                  # Dual-pane Markdown file list, Preview/Raw view switcher
│       └── about.css                   # Runtime spec rows, repo README Markdown viewport
└── ts/settings/
    ├── index.ts                        # Public shell mount/open/close exports
    ├── settings.ts                     # Shell coordinator, ESC close handler, tab routing
    ├── state.ts                        # Isolated settingsState store + category capability rules
    ├── ipc.ts                          # Shared JSON-RPC wrappers + pickDirectoryWithFallback()
    ├── dom.ts                          # Reusable cards, rows, toggles, segmented pills, banners
    ├── left-sidebar/
    │   ├── categories.ts               # Ordered metadata & search filter for all 7 categories
    │   └── sidebar.ts                  # Category search input, keyboard nav, Mobile index header
    └── main-content/
        ├── general/                    # Google Drive sync, workspaces, autofill, system, defaults
        ├── appearance/                 # Bundled fonts, code/table themes, 60fps Thinking Orbs
        ├── models/                     # Research/Work defaults + 13 BYOK providers & discovery
        ├── permissions/                # Tool kill switch, allowed_directories, tool groups
        ├── browser/                    # Built-in & agent browser defaults (under Permissions)
        ├── connectors/                 # Unified MCP connectors suite (stdio/HTTP + inbound allowlist)
        ├── memory/                     # ~/.operon/memory/*.md manager
        └── about/                      # system.info specs, README.md preview, external links
```

---

## 3. Navigation Shell & Shared Controls

### 3.1 Left Category Sidebar (`left-sidebar/categories.ts`, `left-sidebar/sidebar.ts`)
- Top heading displays **`Operon Settings`** cleanly above the category list without a vertical separator line along the sidebar edge.
- **Ordered Categories:**
  1. `General` (`general`)
  2. `Appearance` (`appearance`)
  3. `Models` (`models`)
  4. `Permissions` (`permissions`)
  5. `Browser` (`browser`) — host-aware browser preferences stored under `config/config.json -> browser` (`open_links_in`, `agent_browser_target`, `headless_browser`, `search_engine`, `custom_search_url`, `home_url`, `ask_download_location`, `default_download_dir`, `popup_policy`, `persistent_profile`, `devtools_enabled`, and `browser.clear_all_data` for cookies & site storage only); displays `Runs on Work host` on Mobile. On VS Code, `Execute agent tools in` stays on `External Browser` because `simpleBrowser.show` lacks DOM automation APIs.
  6. `Connectors` (`connectors`) — displays `Runs on Work host` on Mobile
  7. `Schedule` (`schedule`) — displays `Desktop only` off Desktop
  8. `Memory` (`memory`)
  9. `About` (`about`)

### 3.2 Topbar, Close Overlay Button & Hover Contrast Rules (`css/settings/settings.css`)
- **Seamless Topbar Surface (`.settings-content-topbar`):** Shares the main content background (`--bg-canvas` `#000000`) with zero horizontal divider on Desktop so the close button blends directly into the canvas.
- **Close Button (`.settings-close-btn`):** Styled with crimson danger tokens matching the Desktop titlebar's close button (`--danger-glass`, `--danger-border`, `--danger-base` icon, intensifying to `#ff453a` on hover and `rgba(215, 0, 21, 0.36)` on active click). Also dismissible via `Escape` key (when not suppressed inside a child modal) or clicking the backdrop outside the modal frame.
- **Segmented Controls (`.settings-segmented-btn`):** Active pills render `#000000` text on solid `#FFFFFF` (`--accent-mono-bg` / `--accent-mono-fg`). Hover effects are scoped exclusively with `:hover:not(:disabled):not(.is-active)` and `.is-active:hover` explicitly preserves `color: var(--accent-mono-fg)` so active labels remain crisp on hover (applied consistently across general segmented pills, `.perm-mode-btn.is-active.is-allow`, and `.model-default-btn.is-active`).

### 3.3 OS-Native Folder Picker (`pickDirectoryWithFallback`)
Used by **Default Workspaces** (`general.ts`) and **Allowed Directories** (`permissions.ts`) via a dedicated folder icon button (`.settings-browse-icon-btn`), with zero intermediate custom text modal popups:
1. Calls `shell.pick_directory` via JSON-RPC:
   - **Desktop (`apps/tauri/src-tauri/src/lib.rs`):** Runs on `tauri::async_runtime::spawn_blocking` using native platform dialogs (`System.Windows.Forms.FolderBrowserDialog` via hidden `CREATE_NO_WINDOW` STA PowerShell on Windows, `osascript` on macOS, `zenity` / `kdialog` on Linux).
   - **VS Code (`apps/vscode/src/extension.ts`):** Invokes `vscode.window.showOpenDialog({ canSelectFolders: true, canSelectFiles: false })`.
2. **Browser / Chrome / `?mock=1` Fallback:** When `shell.pick_directory` returns `{ supported: false }`, opens the browser's OS directory picker via `window.showDirectoryPicker({ mode: "read" })` (respecting `AbortError` cancel) or a transient `<input type="file" webkitdirectory>` element.

---

## 4. Detailed Page Specifications

### 4.1 General (`main-content/general/general.ts`)
Stores changes across `config.json` (`settings.save_app`) and `profile.json` (`settings.save_profile`):

1. **Google Account & Drive Sync**
   - **Signed Out:** Prompts user with `Sign-In/Up with Google` (`auth.sign_in_google`) for zero-server OAuth + Google Drive `appDataFolder` sync.
   - **Signed In:** Displays user avatar, name, email, `Sync Now` (`sync.now`), and danger-outlined `Sign Out` (`auth.sign_out`).
   - **Sync Switches & Limits (`config.sync`):**
     - `Enable Cloud Sync` (`enabled`)
     - `Sync API Keys & Secrets` (`sync_secrets`)
     - `Sync Chat Sessions` (`sync_sessions`)
     - `Sync Memory Files` (`sync_memory`)
     - `Sync Media Attachments` (`sync_media`) + segmented `Max Media File Size` (`max_media_file_size_bytes`: `5 MB`, `10 MB`, `25 MB`, `50 MB`).
     - `Remote Control Host` (`remote_enabled`, shown on `desktop` and `vscode` — lets signed-in Mobile devices discover and connect P2P over WebRTC with zero configuration).
2. **Default Workspace (`config.workspace`)**
   - `Default Workspace` (`default_dir`) — path input + OS-native folder browse button (`Browse Default Workspace`).
3. **Browser & Form Autofill (`profile.autofill`)**
   - Structured inputs for `Full Name`, `Email`, `Phone`, `City / Location`, `Country`, `GitHub URL`, `LinkedIn URL`, `Portfolio / Website`, persisted on blur.
   - **Custom Fields (`profile.autofill.custom_fields`):** Dynamic key-value pairs for `browser_fill`, editable inline with `+ Add Custom Field` and per-row danger remove buttons.
4. **System & Window Behavior (`config.behavior`)**
   - Shows a `Desktop only` badge and disables controls on `mobile`, `vscode`, and `chrome`:
     - `Launch on System Startup` (`autostart_enabled`)
     - `Minimize to System Tray` (`minimize_to_tray_enabled`)
     - `Start Minimized` (`start_minimized`, requires tray enabled)
     - `Close Button Action` (`close_button_action`: `Exit App` (`0`) vs `Minimize to Tray` (`1`)).
5. **Session & Chat Defaults (`config.behavior`)**
   - Toggle switches synced live with top-bar/session state:
     - `Global Auto-Approve by Default` (`global_auto_approve_default`)
     - `Auto-Scroll Stream Responses` (`auto_scroll_stream`)
     - `Notification on Permission Request` (`notify_on_permission_request`)
     - `Notification on Response Complete` (`notify_on_response_complete`)
     - `Auto-Collapse Reasoning & Tool Cards` (`auto_collapse_reasoning_tools`)
     - `Automatic Update Checks` (`auto_update_checks`)
     - `Compaction Trigger Threshold` (`compaction_threshold_ratio`, `50%–95%` slider in `5%` steps, default `95%`).

### 4.2 Appearance (`main-content/appearance/appearance.ts`)
Live updates document styling attributes (`appState.applyAppearancePreferences`) and persists `config.ui` via `settings.save_app`:

1. **Bundled Typography Grids** (`UI Font`, `Assistant Font`, `Monospace / Code Font`)
   - Selects exclusively among locally bundled fonts (zero OS system fonts):
     - **UI Font:** `OpenSans`, `Inter`, `Roboto`
     - **Assistant Font:** `Literata`, `Lora`, `Merriweather`
     - **Monospace / Code Font:** `KodeMono`, `JetBrains Mono`, `Fira Code`
2. **Code Block & Table Themes**
   - **Code Theme Cards (`code_block_theme`):** `GitHub Dark`, `Midnight OLED`, `Tokyo Night`, `Monokai Matrix` with live syntax preview blocks.
   - **Table Theme Cards (`table_theme`):** `GitHub Dark`, `Modern Minimal`, `Zebra Striped`, `Boxed Grid` with miniature table previews.
3. **Thinking Indicator**
   - `Orb Style` (`thinking_orb_style`): `Composing` (*Undulating Ribbon*), `Shaping` (*Morphing Geometry*), `Working` (*Planetary Orbits*), `Connecting` (*Neural Web*), each rendering a real-time 60fps HTML5 `<canvas>` preview powered by `ThinkingOrbRenderer` (automatically destroyed on tab switch or modal close via `cleanupAppearanceOrbs()`).
   - `Animation Speed` (`thinking_orb_speed`): Segmented pill (`1.5x Normal`, `3.0x Fast`, `4.5x Rapid`).
   - `Use Default Monochrome Thinking Orb` toggle (`use_default_orb`).

### 4.3 Models & Providers (`main-content/models/models.ts`)
Manages `profile.json` (`profile.defaults` & `profile.providers`) and invokes `provider.list` / `provider.discover`:

1. **Mode Defaults View:** Lets users bind independent provider + model selections for **Research Mode** (`research_provider`, `research_model`) and **Work Mode** (`work_provider`, `work_model`).
2. **Providers List View:** Uniform grid/list of all **13 BYOK & local providers**, each with bundled brand SVG icons, active model subtitle, and configured status indicator:
   - `gemini`, `anthropic`, `openai`, `openrouter`, `groq`, `deepseek`, `mistral`, `moonshot`, `qwen`, `nvidia`, `huggingface`, `ollama`, `custom`.
3. **Provider Setup Drill-Down Subview:**
   - **Enable Provider** toggle.
   - **Base URL** input (prefilled with `defaultBaseUrl`, editable for proxies, Ollama, or custom OpenAI-compatible endpoints).
   - **API Key** input with masked password field + eye reveal toggle (`keyRequired === false` for Ollama/Custom). Keys are written through `settings.save_profile` and returned redacted (`api_key_redacted`) in subsequent reads.
   - **Live Model Discovery (`provider.discover`):** Queries live endpoints or local Ollama models, supports live text search filtering, renders model capability badges (`Tools`, `Vision`, `Reasoning`, context window e.g. `1M` / `200K`), and provides single-click **Set Research** / **Set Work** default buttons.

### 4.4 Permissions (`main-content/permissions/permissions.ts`)
Implements single-owner tool policies matching `docs/PERMISSION-and-TOOLS.md` and persists `permissions.json` via `settings.save_permissions`:

1. **Master Kill Switch:**
   - Top `tools_enabled` toggle; completely shuts down tool execution when disabled (`ask_question` remains exempt).
2. **Crimson Red Risk Guardrails (`collectHighRiskPermissionWarnings`):**
   - Renders high-visibility `.settings-danger-banner` warnings whenever sensitive tools (`run_command`, `write_file`, `edit_file`, `browser_click`, `browser_fill`, `browser_navigate`, or destructive MCP tools matching `delete|remove|drop|destroy`) are set to `allow`.
3. **Allowed Directories (`allowed_directories`):**
   - Text input paired with the OS-native folder browse button (`#btn-perm-browse-dir`) and `+ Add Directory` action. Preserves canonical cross-OS paths verbatim (Windows drive paths, POSIX `/...`, `~/...`) with per-chip removal buttons.
4. **Expandable Tool Groups (Collapsed by Default):**
   - Categories: **Filesystem Tools** (`fs_tools`), **Global Tools** (`global_tools`), **Browser Automation Tools** (`browser_tools`), plus each discovered **MCP Connector** (`mcp_tools.servers[id]`).
   - Header 3-state control (`Allow All`, `Ask All`, `Deny All`, auto-switching to `Custom` when individual child tools diverge).
   - Per-tool 3-state segmented buttons (`Allow`, `Ask`, `Deny`) with high-risk badges on sensitive tools and instant cascade recalculation.

### 4.5 Connectors (`main-content/connectors/connectors.ts`)
Unified **MCP Connectors** manager backed directly by `config/mcp.json` (`settings.save_mcp` & `mcp.test`)—Operon does not ship hardcoded platform channel SDKs; users connect any prebuilt `stdio` or `http` MCP server:

- **Connectors List View:**
  - **Add** opens options for a marketplace, an archive, or a custom MCP connector. **Connect archive** imports an MCP Bundle or compatible plugin ZIP on Desktop.
  - **Browse** shows the official MCP Registry and saved Git or local marketplaces. Install compatible npm servers from the registry, preview and install marketplace plugins (including bundled `skills/` and skills-only plugins), or use **Find connectors** to inspect an external Git plugin. Adding an HTTPS connector from Browse also checks its origin for `/.well-known/agent-skills/index.json` (or `/.well-known/skills/index.json`). **Installed** shows the configured connectors. [MCP connector features](../architecture/MCP-CONNECTORS.md)
  - Lists every configured entry in `mcp.servers` with status (`Enabled` / `Disabled`), transport badge (`stdio` / `http` / `skills`), and an `Inbound` badge when `inbound.enabled` is active.
- **Connector Subview Controls:**
  - `<- Back` navigation button, `Enabled` toggle, transport switcher (`stdio` command/args/env vs. `http` endpoint/headers — hidden for skills-only connectors), optional **Inbound Allowlist** toggle + sender ID chip editor + workspace path picker, `Test Connection` (`mcp.test`), `Sign in` / `Check Skills` (`mcp.discover_skills`) on HTTPS connectors, `Delete Connector`, and explicit `Save Connector` (`settings.save_mcp`).
  - **Skills Card:** When `server.skills` is non-empty, displays each discovered skill's name, description, `SKILL.md` path, and an enable/disable toggle with **Save Skills**.
  - Non-desktop surfaces (`mobile`, `vscode`, `chrome`) retain inspect/edit access to synced configuration while displaying a `Desktop only` badge and banner clarifying that MCP connector processes execute on Desktop.

### 4.6 Memory (`main-content/memory/memory.ts`)
Persistent Markdown memory workspace mapped to `~/.operon/memory/*.md`:

1. **Top Toolbar:** File search filter (`Filter memory files...`), `+ New Topic` creation button (validated cleanly via `normalizeMemoryTopicFilename`, rejecting path traversal `..` or `/` and ensuring `.md` suffix), and refresh button.
2. **Left File List:** Lists all files with sizes (`formatMemoryFileSize`), highlighting protected core files (`SOUL.md`, `MEMORY.md`) whose delete button is disabled and guarded by RPC `-32001` on the backend.
3. **Right Viewer / Editor:**
   - Top header switcher toggling between **Preview** (rendered via Operon's shared Markdown engine) and **Raw** (`<textarea>` Markdown editor).
   - Bottom-docked dirty status indicator + **Save** button (`settings.memory_write`), plus per-item confirmation delete dialog (`settings.memory_delete`) for non-protected topic files.

### 4.7 About (`main-content/about/about.ts`)
1. **Runtime & Capabilities (`system.info`):** Displays `Version`, `Host Surface`, `Operating System`, `Data Directory` (`operon_home`), `Surface Capabilities` (`Shell`, `Browser`, `Connectors`, `Remote`), and `UI Architecture`.
2. **Repository README Preview:** Fetches upstream `README.md` (`lukagray-dev/Operon`) with automatic fallback to bundled `readmeData.ts` so strict-CSP VS Code/Chrome WebViews or offline devices still render rich Markdown documentation.
3. **External Links:** `GitHub`, `Documentation`, and `Report Issue` buttons invoking `shell.open_external` (validated `https://` URLs on Desktop/VS Code/Chrome).

---

## 5. JSON-RPC 2.0 Method & Event Reference

| Method / Notification | Direction | Purpose |
| :--- | :--- | :--- |
| `settings.get` | UI -> Host/Daemon | Loads initial `{ app, profile_redacted, permissions, mcp, cron }` bundle |
| `settings.save_app` | UI -> Host/Daemon | Persists `config.json` (sync flags, default workspace, behavior, UI fonts/themes/orbs) |
| `settings.save_profile` | UI -> Host/Daemon | Persists `profile.json` (autofill fields, provider configs, defaults); returns redacted profile |
| `settings.save_permissions` | UI -> Host/Daemon | Persists `permissions.json` (single-owner tool policies & directory allowlists) |
| `settings.save_mcp` | UI -> Host/Daemon | Persists `mcp.json` (MCP server definitions & optional inbound allowlists) |
| `settings.save_cron` | UI -> Host/Daemon | Persists `cron.json` (scheduled tasks & connector delivery targets) |
| `mcp.test` | UI -> Host/Daemon | Probes an MCP connector (`initialize` + `tools/list`) and returns discovered tools |
| `provider.list` / `provider.discover` | UI -> Host/Daemon | Lists configured providers and probes live model catalogs |
| `auth.signin` / `auth.signout` / `sync.now` | UI -> Host/Daemon | Zero-server Google OAuth + Drive `appDataFolder` sync trigger |
| `settings.memory_list` / `settings.memory_read` / `settings.memory_write` / `settings.memory_delete` | UI -> Host/Daemon | Persistent Markdown CRUD (`-32001` on deleting protected `SOUL.md`/`MEMORY.md`) |
| `system.info` / `shell.open_external` | UI -> Host/Daemon | Reads runtime capabilities and safely opens external HTTPS URLs |
| `shell.open_settings` | UI -> Host | Opens Settings in a dedicated VS Code `WebviewPanel` or Chrome tab (`{ tab }`) |
| `shell.pick_directory` | UI -> Host | Launches native OS folder dialog on Desktop & VS Code (`{ supported, path }`) |
| `storage.changed` | Host -> UI (Notification) | Broadcasts `{ scopes: [...] }` so active views stay synchronized across open panels/tabs |

---

## 6. Verification Checklist

Run across all targets after Settings UI changes:

```powershell
Set-Location d:\Operon\apps\ui; npm run typecheck; npm test; npm run build
Set-Location d:\Operon\apps\vscode; npm run typecheck; npm test; npm run build
Set-Location d:\Operon; cargo test -p operon-tauri
Set-Location d:\Operon; node scripts/build-all.mjs
```
