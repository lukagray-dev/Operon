# Summary Panel & Right Sidebar UI (`docs/ui/SUMMARY-PANEL-AND-RIGHT-SIDEBAR.md`)

This document specifies the **Session Summary / Overview Panel** (`apps/ui/src/ts/main-content/summary-panel/`) and the **Right Sidebar** (`apps/ui/src/ts/right-sidebar/`), including surface/mode gating, responsive layouts, Tabbar management, the Shared Second Topbar, and the split Explorer (`exp-sidebar` + `exp-editor`) UI.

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
  * **Artifacts:** Extracted from `create_plan` and `.operon/` / `SUMMARY.md` / `PLAN.md` writes with count badge and inline preview.
  * **Media:** Extracted from `media_ref` user attachments and `view_media` calls with count badge and size metadata.

---

## 2. Right Sidebar (`apps/ui/src/ts/right-sidebar/`)

### 2.1 Shell & Responsive Placement
* **Desktop (`data-host="desktop"`):** Docked, left-edge resizable panel on the right of `#main-viewport` (`min-width: 320px`, `max-width: 72vw`), switching to an overlay drawer at `<= 680px`.
* **VS Code, Chrome & Mobile:** Right-aligned Liquid Glass overlay drawer with `#right-sidebar-backdrop` and `Escape` / outside-click dismissal.

### 2.2 First Topbar — Tabbar (`right-sidebar/topbar/topbar.ts`)
* Displays opened tabs (`explorer`, `review`, `terminal`, `browser`, `side-chat`) with file-type or action icons, close buttons (`×`), and file-path deduplication.
* Clicking the **`+`** button (`rightSidebarState.showEmptyState()`) returns `#right-sidebar-main` to the Empty State while keeping all open tabs intact on the Tabbar.
* Automatically hides when `0` tabs are open in docked mode.

### 2.3 Shared Second Topbar (`right-sidebar/second-topbar/secondTopbar.ts`)
* Rendered directly below the Tabbar whenever a tab is active (hidden in Empty State).
* For `"explorer"` tabs: displays clickable workspace/folder/file breadcrumbs (`Workspace > folder > ... > file`) on the left, plus `⋮` options (`Copy Relative Path`, `Close Other Tabs`, `Close Tab`), **Toggle Explorer** (`panel-left.svg`), and **Refresh** (`refresh-cw.svg`) on the right.

### 2.4 Empty State (`right-sidebar/main-content/emptyState.ts`)
* Houses the **`Search or enter a URL`** omnibox + `⋮` menu at the top, followed by:
  1. **Quick Actions:** `Review`, `Open File`, `Terminal`, `Browser`, `Side Question`.
  2. **Artifacts:** Live count badge + `Walkthrough` / `Implementation Plan` rows.
  3. **Modified Files:** Live count badge + dev-tools file icon, basename, and muted directory path.
* Background Tasks are intentionally omitted.

### 2.5 Dedicated Explorer (`right-sidebar/main-content/explorer/`)
* **`exp-sidebar/` (`expSidebar.ts`, `state.ts`, `ipc.ts`, `types.ts`):** Left-hand resizable, collapsible workspace tree populated via `workspace.list_entries`, sorted directories-first with `Collapse All` and `Refresh` controls.
* **`exp-editor/` (`expEditor.ts`, `state.ts`, `types.ts`):** Right-hand VS Code-style code viewer with line-number gutter, syntax highlighting via bundled `window.hljs`, status bar, and session-transcript preview support.

---

## 3. CSS & Test Coverage
* **Styles:** Mirrored in `apps/ui/src/css/main-content/summary-panel/summary-panel.css` and `apps/ui/src/css/right-sidebar/{right-sidebar.css, topbar/topbar.css, second-topbar/second-topbar.css, main-content/empty-state.css, main-content/explorer/{exp-sidebar.css, exp-editor.css}}`, linked in `apps/ui/src/index.html`.
* **Unit Tests:** `apps/ui/tests/summary-panel.test.ts`, `apps/ui/tests/right-sidebar.test.ts`, and `apps/ui/tests/topbar.test.ts` (**76/76** passing in `apps/ui`).
