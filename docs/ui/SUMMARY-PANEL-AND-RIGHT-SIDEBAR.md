# Summary Panel & Right Sidebar UI (`docs/ui/SUMMARY-PANEL-AND-RIGHT-SIDEBAR.md`)

This document specifies the **Session Summary / Overview Panel** (`apps/ui/src/ts/main-content/summary-panel/`) and the **Right Sidebar** (`apps/ui/src/ts/right-sidebar/`), including surface/mode gating, responsive layouts, Tabbar management, the Shared Second Topbar, Explorer, Terminal, Side Question, Artifacts, and Review panels.

---

## 1. Session Summary / Overview Panel (`apps/ui/src/ts/main-content/summary-panel/`)

### 1.1 Surface & Mode Eligibility
* **Desktop (`data-host="desktop"`) + Work Mode:** Toggled via `#btn-topbar-summary` in `#main-content-topbar` when a Work session is active.
* **Mobile (`data-host="mobile"`) + Work Mode + Remote Cockpit Connected (`remoteStatus.connected === true`):** Toggled via `Summary` / `Hide Summary` in the Topbar `•••` overflow menu.
* **Excluded Everywhere Else:** Hidden and disabled on `vscode`, `chrome`, `research` mode on all surfaces, and disconnected `mobile`. Switching to `research` mode, clearing the active session, or disconnecting Mobile Remote Cockpit automatically resets `appState.overviewOpen` to `false`.

### 1.2 Responsive Layout
* **Desktop Docked (`stageWidth >= 780px`):** `#summary-panel` (`292px`) sits on the right side of `#main-workspace-stage` as a flex sibling to `#main-conversation-column`, pushing the conversation and input panel to the left while hugging its content height (`align-self: flex-start; max-height: calc(100% - 20px)`).
* **Desktop Floating (`stageWidth < 780px` or `Float Panel` override):** Renders as an elevated Liquid Glass overlay anchored to the top-right (`max-height: calc(100% - 20px)`) with `Escape` and backdrop dismissal.
* **Mobile Bottom Sheet (`data-host="mobile"`):** Slides up from the bottom of the screen up to `50vh` (`50%` vertical height) with grabber handle, safe-area padding, backdrop dismissal, and Android predictive back integration (`mobileNav.ts`).

### 1.3 Contents & Actions
* **Header:** `Overview` title + `⋮` overflow menu (`Dock Panel` / `Float Panel` when wide, `Refresh`, `Close Overview`).
* **Primary Navigation Rows:** `Review`, `Files`, `Terminal`, and `Side Chat` (calling `appState.openSummaryTarget(...)` and rendering lightweight inline previews inside `#summary-panel` until full Right Sidebar sub-views are mounted).
* **Session-Derived Sections:**
  * **Todos (Work mode only, Desktop & VS Code):** Live checklist hydrated from `bundle.todos` and updated mid-turn via `SessionEvent::TodosUpdated`, with completed/total badge (`2/5`) and monochrome status indicators. Mobile shows todos inline only.
  * **Artifacts:** Extracted from `create_plan` and `.operon/` / `SUMMARY.md` / `PLAN.md` writes with count badge and inline preview.
  * **Background Tasks (Work mode):** Derived from backgrounded `run_command` and `manage_task` tool calls. Shows a loading spinner (`animations/loading.svg`) while running and a checkmark (`right-sidebar/check.svg`) once completed/killed.
  * **Media:** Extracted from `media_ref` user attachments and `view_media` calls with count badge and size metadata.

---

## 2. Right Sidebar (`apps/ui/src/ts/right-sidebar/`)

### 2.1 Shell & Responsive Placement
* **Desktop (`data-host="desktop"`):** Docked, left-edge resizable panel on the right of `#main-viewport` (`min-width: 320px`, `max-width: 72vw`), switching to an overlay drawer at `<= 680px`.
* **VS Code, Chrome & Mobile:** Right-aligned Liquid Glass overlay drawer with `#right-sidebar-backdrop` and `Escape` / outside-click dismissal.

### 2.2 First Topbar — Tabbar (`right-sidebar/topbar/topbar.ts`)
* Displays opened tabs (`explorer`, `review`, `terminal`, `browser`, `side-chat`, `artifacts`) with file-type or action icons, close buttons (`×`), and file-path deduplication.
* Clicking the **`+`** button (`rightSidebarState.showEmptyState()`) returns `#right-sidebar-main` to the Empty State while keeping all open tabs intact on the Tabbar.
* Automatically hides when `0` tabs are open in docked mode.

### 2.3 Shared Second Topbar (`right-sidebar/second-topbar/secondTopbar.ts`)
* Rendered directly below the Tabbar whenever a tab is active (hidden in Empty State) and adapts cleanly per tab kind:
  * **`"explorer"`:** Clickable breadcrumbs (`Workspace > folder > ... > file`) on the left, plus `⋮` options (`Copy Relative Path`, `Close Other Tabs`, `Close Tab`), **Toggle Explorer** (`panel-left.svg`), and **Refresh** (`refresh-cw.svg`) on the right.
  * **`"review"`:** Scope selector (`Uncommitted` vs `Agent Edits`) + live `+N -M` summary on the left; `[Commit | ▾]` split CTA (opening the Commit dialog or stage mode menu), `⋮` options, **Filter Files** (`search.svg`), and **Toggle Changes Explorer** (`panel-left.svg`) on the right.
  * **`"terminal"`:** Active shell title (`powershell.exe` / `bash`) on the left; **New Terminal** (`+`) and **Toggle Terminals List** (`panel-right.svg`) on the right.
  * **`"side-chat"`:** Dynamic title (`New Side Question` or `Side Question: <Topic>`) on the left; **New Side Question** (`message-square-plus.svg`) and **Delete / Clear Side Question** (`trash.svg`) on the right.
  * **`"artifacts"`:** Artifact title (`Walkthrough`, `Implementation Plan`, etc.) on the left; `⋮` options (`Copy Markdown`, `Open in Explorer`, `Close Tab`), **Refresh**, and **Close** on the right.

### 2.4 Empty State (`right-sidebar/main-content/emptyState.ts`)
* Houses the **`Search or enter a URL`** omnibox + `⋮` menu at the top, followed by:
  1. **Quick Actions:** `Review`, `Open File`, `Terminal`, `Browser`, `Side Question`.
  2. **Artifacts:** Live count badge + `Walkthrough` / `Implementation Plan` rows (opening dedicated `"artifacts"` viewer tabs).
  3. **Background Tasks (Work mode):** Shown when one or more background shell tasks exist in the session, displaying `loading.svg` while running and `check.svg` once completed/killed.
  4. **Modified Files:** Live count badge + dev-tools file icon, basename, and muted directory path.

### 2.5 Dedicated Explorer (`right-sidebar/main-content/explorer/`)
* **`exp-sidebar/` (`expSidebar.ts`, `state.ts`, `ipc.ts`, `types.ts`):** Left-hand resizable, collapsible workspace tree styled to match `apps/ui/src/ts/left-sidebar` (`--bg-surface-1` pane, `30px` rows, `--bg-surface-2` selection pills, `11.5px` header), populated via `workspace.list_entries`, sorted directories-first with `Collapse All` and `Refresh` controls.
* **`exp-editor/` (`expEditor.ts`, `state.ts`, `types.ts`):** Right-hand VS Code-style code viewer with line-number gutter, syntax highlighting via bundled `window.hljs`, status bar, and session-transcript preview support.

### 2.6 Review Panel (`right-sidebar/main-content/review/`)
* **`rev-explorer/` (`revExplorer.ts`), `rev-editor/` (`revEditor.ts`), `state.ts`, `ipc.ts`, `review.ts`:** Mirrors `left-sidebar` / `exp-sidebar` and `exp-editor` with full-file red/green Myers diffs, branch lookup (`workspace.branches`), and Git commit dispatch (`git.commit`) routed strictly via `getRpc()`.

### 2.7 Terminal Panel (`right-sidebar/main-content/terminal/`)
* **`main-content/` (`terminalMain.ts`), `ipc.ts`, `state.ts`:** Mounts bundled `xterm.js` + `FitAddon` (`apps/ui/src/assets/vendor/xterm/`) in Strict OLED `#000000` canvas, routing `terminal.spawn` and `terminal.exec` strictly through `getRpc()` (mocked under `?mock=1` in `shared/mockTransport.ts`), with DOM fallback.
* **`right-sidebar/` (`terminalSidebar.ts`):** Collapsible `Terminals` drawer listing open shell instances with `+` spawn and hover kill controls.

### 2.8 Side Question Panel (`right-sidebar/main-content/side-question/`)
* **`sideQuestion.ts`, `state.ts`, `ipc.ts`, `types.ts`:** Off-thread Q&A panel dispatching `side_chat.send` strictly via `getRpc()`, featuring the centered empty state, right-aligned user prompt cards (relative age, Copy, Re-ask), left-aligned Markdown replies (`renderMarkdownIntoElement`), and a bottom composer mirroring `apps/ui/src/ts/main-content/input/` (`.input-pill`, `+` trigger, `.input-icon-btn`, `.input-send-btn`, and `.input-footer` model selector + `WebViewVoiceController` voice input).

### 2.9 Artifacts Viewer (`right-sidebar/main-content/artifacts/`)
* **`artifacts.ts`, `state.ts`, `types.ts`:** Resolves `Walkthrough` (`.operon/SUMMARY.md`), `Implementation Plan` (`.operon/PLAN.md`), and workspace artifacts into full scrollable Markdown typography via `renderMarkdownIntoElement`.

---

## 3. CSS & Test Coverage
* **Styles:** Mirrored in `apps/ui/src/css/main-content/summary-panel/summary-panel.css` and `apps/ui/src/css/right-sidebar/` (`right-sidebar.css`, `topbar/topbar.css`, `second-topbar/second-topbar.css`, `main-content/empty-state.css`, `main-content/explorer/{exp-sidebar.css, exp-editor.css}`, `main-content/review/{rev-explorer.css, rev-editor.css, review.css}`, `main-content/terminal/{main-content.css, right-sidebar.css}`, `main-content/side-question/side-question.css`, `main-content/artifacts/artifacts.css`) along with bundled `xterm.css`/`xterm.js`/`addon-fit.js` linked in `apps/ui/src/index.html`.
* **Unit Tests:** `apps/ui/tests/summary-panel.test.ts`, `apps/ui/tests/right-sidebar.test.ts`, and `apps/ui/tests/topbar.test.ts` (**80/80** passing in `apps/ui`).
