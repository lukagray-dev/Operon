# Operon Titlebar UI Specification (`docs/ui/TITLEBAR.md`)

This document defines the architecture, layout, visual styling, desktop-only surface gating, JSON-RPC 2.0 contracts, and native Tauri window configuration for Operon's custom Titlebar.

---

## 1. Surface Scope (Desktop Only)

Operon uses one shared static bundle ([apps/ui/src/index.html](../../apps/ui/src/index.html)) across all four surfaces (`desktop`, `mobile`, `vscode`, `chrome`). The custom titlebar is rendered **exclusively on Desktop** (`<html data-host="desktop">`):

* **CSS Guard ([apps/ui/src/css/app.css](../../apps/ui/src/css/app.css), [apps/ui/src/css/titlebar/titlebar.css](../../apps/ui/src/css/titlebar/titlebar.css)):**
  * `.titlebar` defaults to `display: none` and activates strictly under `html[data-host="desktop"] .titlebar { display: flex; }`.
  * `html:not([data-host="desktop"]) #app-titlebar { display: none; }` enforces zero leakage on `mobile`, `vscode`, and `chrome`.
  * `#main-viewport` uses `flex: 1; min-height: 0;` so non-desktop hosts automatically occupy 100% of the viewport height without titlebar offsets.
* **TypeScript Guard ([apps/ui/src/ts/titlebar/titlebar.ts](../../apps/ui/src/ts/titlebar/titlebar.ts)):**
  * `initTitlebar(host)` returns `false` immediately when `host !== "desktop"`, attaching zero event listeners on non-desktop surfaces.

---

## 2. File & Module Layout

| Layer | File | Responsibility |
| :--- | :--- | :--- |
| **HTML** | [apps/ui/src/index.html](../../apps/ui/src/index.html) | Static `#app-titlebar` markup, 5 dropdown menus, drag spacer, window action buttons |
| **Tokens** | [apps/ui/src/css/shared/tokens.css](../../apps/ui/src/css/shared/tokens.css) | Monochrome palette, Liquid Glass variables, bundled fonts, titlebar sizing (`36px`) |
| **Base Layout** | [apps/ui/src/css/app.css](../../apps/ui/src/css/app.css) | Sharp zero-radius/borderless `#app`, full-height flex column, non-desktop hide guard |
| **Bar & Controls CSS** | [apps/ui/src/css/titlebar/titlebar.css](../../apps/ui/src/css/titlebar/titlebar.css) | Titlebar surface (`--bg-surface-1`, borderless), brand hover swap, window control masks |
| **Menus CSS** | [apps/ui/src/css/titlebar/menu.css](../../apps/ui/src/css/titlebar/menu.css) | Trigger buttons, Liquid Glass dropdown popovers, checkable gutter (`settings/check.svg`) |
| **Entrypoint** | [apps/ui/src/ts/titlebar/titlebar.ts](../../apps/ui/src/ts/titlebar/titlebar.ts) | `initTitlebar(host)` Desktop-only orchestrator called from [app.ts](../../apps/ui/src/ts/app.ts) |
| **Window Actions** | [apps/ui/src/ts/titlebar/actions.ts](../../apps/ui/src/ts/titlebar/actions.ts) | Minimize/Maximize/Close, `classifyTitlebarPointerDown`, resize sync, brand sidebar toggle |
| **Menu Controller** | [apps/ui/src/ts/titlebar/menu.ts](../../apps/ui/src/ts/titlebar/menu.ts) | Click/hover/Escape/outside dismissal, `View` & `Mode` checkmark sync, menu item actions |
| **RPC Adapter** | [apps/ui/src/ts/titlebar/ipc.ts](../../apps/ui/src/ts/titlebar/ipc.ts) | Typed wrappers over `getRpc().call(...)` (zero direct `__TAURI_INTERNALS__` access) |
| **Shared State** | [apps/ui/src/ts/shared/state.ts](../../apps/ui/src/ts/shared/state.ts) | Reactive `appState` (`sidebarOpen`, `rightSidebarOpen`, `gitDiffOpen`, `terminalOpen`, `activeMode`, `isMaximized`, `activeMenu`) |
| **Desktop Shell** | [apps/tauri/src-tauri/src/lib.rs](../../apps/tauri/src-tauri/src/lib.rs) & [tauri.conf.json](../../apps/tauri/src-tauri/tauri.conf.json) | Frameless window (`decorations: false`, `shadow: false`), Windows DWM sharp corners & border removal, `window.*` / `shell.open_external` RPC handlers |

---

## 3. Visual Design & Sharp Frameless Window Chrome

### 3.1 Monochrome & Liquid Glass Styling
* **Titlebar Surface:** Uses `--bg-surface-1` (`#0a0a0a`) at `36px` height (`--titlebar-height`) with **no bottom separator hairline** (`border: none`) so it transitions seamlessly into adjacent surfaces.
* **Liquid Glass Dropdowns:** `.dropdown-menu` popovers use `--glass-bg-elevated` (`rgba(34, 34, 34, 0.72)`), `backdrop-filter: var(--glass-blur)`, `--glass-border`, `--glass-specular-top`, `--glass-shadow`, and `--radius-badge` (`10px`).
* **Typography:** Menu labels render in `--ui-font` (`Operon OpenSans` by default) and keyboard shortcut hints (`.dropdown-item-shortcut`) render in `--mono-font` (`Operon KodeMono` by default). Zero system font fallbacks.
* **Window Action Buttons:**
  * Minimize (`minimize.svg`) and Maximize/Restore (`maximize.svg` / `unmaxmize.svg`) use monochrome hover states (`rgba(255, 255, 255, 0.08)`).
  * Close (`close.svg`) uses strict semantic danger tokens (`--danger-base`, `--danger-glass`, `--danger-border`) on hover/active.

### 3.2 Sharp Corners & Zero Window Outline Border
Both the WebView DOM and the native Tauri Desktop shell enforce crisp rectangular edges with zero rounded corners or window outline borders:

1. **WebView CSS ([apps/ui/src/css/app.css](../../apps/ui/src/css/app.css)):** `html`, `body`, and `#app` enforce `border-radius: 0; border: none; outline: none;`.
2. **Tauri Window Config ([apps/tauri/src-tauri/tauri.conf.json](../../apps/tauri/src-tauri/tauri.conf.json)):** Sets `"decorations": false` and `"shadow": false` on the `"main"` window.
3. **Windows 11 DWM Attributes ([apps/tauri/src-tauri/src/lib.rs](../../apps/tauri/src-tauri/src/lib.rs)):** During Desktop `.setup()`, `apply_window_dwm_styling` invokes `DwmSetWindowAttribute` on the window `HWND`:
   * `DWMWA_WINDOW_CORNER_PREFERENCE` (`33`) $\rightarrow$ `DWMWCP_DONOTROUND` (`1`) for sharp rectangular corners.
   * `DWMWA_BORDER_COLOR` (`34`) $\rightarrow$ `DWMWA_COLOR_NONE` (`0xFFFFFFFE`) to remove the Windows 11 outline border completely.

---

## 4. Layout Structure & Interactive Controls

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ [Brand/Sidebar]  File  View  Mode  Window  Help     <drag spacer>  ─ □ × │
└─────────────────────────────────────────────────────────────────────────┘
```

### 4.1 Brand Logo & Left Sidebar Toggle (`#brand-container`)
* Displays `./assets/logo.svg` (`20px × 20px`) at rest.
* On pointer hover (`.brand-container.hovered`), swaps to `#brand-toggle-icon` masked with `sidebar-opened.svg` (`brand-toggle-icon--opened`) or `sidebar-closed.svg` (`brand-toggle-icon--closed`) reflecting `appState.getSidebarOpen()`.
* Clicking toggles `appState.toggleSidebar()` and keeps the `View -> Left Sidebar` checkmark synchronized.

### 4.2 Dragging & Double-Click Maximize (`classifyTitlebarPointerDown`)
Single-click window dragging and double-click maximize are separated deterministically in [actions.ts](../../apps/ui/src/ts/titlebar/actions.ts):
* Left mouse button (`button === 0`) outside interactive controls (`button`, `.dropdown-menu`, `.brand-container`) on draggable regions (`#app-titlebar`, `.titlebar-drag-spacer`, `.titlebar-left`, `.titlebar-menus`):
  * **Odd click (`detail % 2 === 1`):** Calls `startWindowDraggingIpc()` (`window.start_dragging`).
  * **Even click (`detail % 2 === 0`):** Calls `toggleMaximizeWindowIpc()` (`window.toggle_maximize`) **without** calling `start_dragging` so Windows does not interpret the second click as an Aero Snap tear-off.
* Window `resize` events (Aero Snap, `Win+Up`/`Win+Down`) trigger a `requestAnimationFrame`-coalesced `isWindowMaximizedIpc()` sync so `#icon-max-restore` stays accurate.

---

## 5. Application Menus (`File`, `View`, `Mode`, `Window`, `Help`)

Menus support click-to-toggle, hover-switching while any menu is open (`resolveMenuTriggerHover`), outside-click dismissal, and `Escape` dismissal.

### 5.1 Menu Inventory & Checkmarks

| Menu | Item ID | Label | Shortcut | Behavior & State Binding |
| :--- | :--- | :--- | :--- | :--- |
| **File** | `menu-item-new-chat` | `New Conversation` | `Ctrl+N` | Calls `session.create` with active `mode` & `workspace_dir`; sets `appState.activeSessionId` |
| **File** | `menu-item-open-project` | `Open Project` | `Ctrl+O` | Ensures `appState.setSidebarOpen(true)` (state-driven hook for project picker) |
| **File** | `menu-item-settings` | `Settings` | `Ctrl+,` | Sets `appState.setSettingsOpen(true)` |
| **View** | `menu-item-view-left-sidebar` | `Left Sidebar` | `Ctrl+B` | Calls `appState.toggleSidebar()`; shows check icon (`settings/check.svg`) when `sidebarOpen` |
| **View** | `menu-item-view-right-sidebar` | `Right Sidebar` | — | Calls `appState.toggleRightSidebar()`; shows check icon when `rightSidebarOpen` |
| **View** | `menu-item-view-git-diff` | `Git Diff` | `Ctrl+G` | Calls `appState.toggleGitDiff()`; shows check icon when `gitDiffOpen` |
| **View** | `menu-item-view-terminal` | `Terminal` | ``Ctrl+` `` | Calls `appState.toggleTerminal()`; shows check icon when `terminalOpen` |
| **Mode** | `menu-item-mode-work` | `Work` | — | Sets `appState.setActiveMode("work")`; shows check icon when `activeMode === "work"` |
| **Mode** | `menu-item-mode-research` | `Research` | — | Sets `appState.setActiveMode("research")`; shows check icon when `activeMode === "research"` |
| **Window** | `menu-item-close-window` | `Close Window` | `Ctrl+W` | Calls `closeWindowIpc()` (`window.close`) |
| **Window** | `menu-item-exit` | `Exit` | `Ctrl+Q` | Calls `exitApplicationIpc()` (`window.exit`) |
| **Help** | `menu-item-documentation` | `Documentation` | — | Opens repository docs via `shell.open_external` |
| **Help** | `menu-item-check-update` | `Check for update` | — | State-driven placeholder for updater module |
| **Help** | `menu-item-report-bug` | `Report bug` | — | Opens GitHub issues via `shell.open_external` |
| **Help** | `menu-item-about` | `About` | — | Sets `appState.setSettingsOpen(true)` |
| **Help** | `menu-item-follow-creator` | `Follow creator` | — | Opens creator link via `shell.open_external` |
| **Help** | `menu-item-see-repo` | `See repo` | — | Opens repository via `shell.open_external` |

---

## 6. JSON-RPC 2.0 Transport & Mock Routing

In accordance with [docs/UI-ARCHITECTURE-AND-MOCKING.md](../UI-ARCHITECTURE-AND-MOCKING.md), [apps/ui/src/ts/titlebar/ipc.ts](../../apps/ui/src/ts/titlebar/ipc.ts) routes all calls through `getRpc()`:

* **Tauri Desktop (`apps/tauri/src-tauri/src/lib.rs`):** `rpc_call` intercepts `window.minimize`, `window.toggle_maximize`, `window.is_maximized`, `window.close`, `window.start_dragging`, `window.exit`, and `shell.open_external` (enforcing `https://` scheme and rejecting shell metacharacters) directly on `WebviewWindow` / `AppHandle`. Domain methods (`session.create`, etc.) pass through to `DaemonBridge`.
* **Mock Mode (`?host=desktop&mock=1`):** [apps/ui/src/ts/shared/mockTransport.ts](../../apps/ui/src/ts/shared/mockTransport.ts) tracks `isMaximized`, `isMinimized`, `isClosed`, and `openedUrls` in memory and returns spec-compliant JSON-RPC 2.0 envelopes.

---

## 7. Verification Commands

* **UI Typecheck, Unit Tests & Bundle:**
  * `npm run typecheck` (in `apps/ui/`)
  * `npm test` (in `apps/ui/`, covering [host-and-rpc.test.ts](../../apps/ui/tests/host-and-rpc.test.ts) and [titlebar-and-mock.test.ts](../../apps/ui/tests/titlebar-and-mock.test.ts))
  * `npm run build` (in `apps/ui/`)
* **Tauri Desktop Rust Checks & Tests:**
  * `cargo test -p operon-tauri`
  * `cargo check --workspace`
* **Cross-Surface Staging:**
  * `node scripts/build-all.mjs`
