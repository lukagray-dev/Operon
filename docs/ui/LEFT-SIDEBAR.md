# Operon Left Sidebar UI Specification (`docs/ui/LEFT-SIDEBAR.md`)

This document defines the architecture, cross-surface drawer mechanics, `Operon Work/Research >` mode switcher, Google profile footer, session grouping, context menu dialogs, and JSON-RPC 2.0 contracts for Operon's shared **Left Sidebar**.

---

## 1. Surface Behavior & Default States (`<html data-host="...">`)

All four surfaces load the exact same [index.html](../../apps/ui/src/index.html) and [sidebar.ts](../../apps/ui/src/ts/left-sidebar/sidebar.ts), adapting automatically via `<html data-host="...">` and `appState.initHostDefaults(host)`:

| Surface (`data-host`) | Default Open? | Default Mode | Drawer Presentation | Toggle Trigger Location | Mode Switching |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`desktop`** | `true` | `research` | Docked, edge-resizable (`200px`–`450px`, capped at `75%` of viewport, default `288px`) | Titlebar `#brand-container` & `View -> Left Sidebar` (`#btn-main-sidebar-toggle` hidden) | Switches freely between `Research` and `Work` |
| **`mobile`** | `false` | `research` | **Push Navigation Drawer** (`min(75vw, 340px)`): pushes `#content-pane` right via `--drawer-progress`, swipeable anywhere on `#main-viewport` | Top-left Liquid Glass capsule button `#btn-main-sidebar-toggle` + horizontal swipe | **Research-only locally** (see §1.1 below) |
| **`vscode`** | `false` | `work` | **Overlay Drawer (up to 75%)** (`width: min(75%, 340px); min-width: min(180px, 75%); max-width: 75%;`) with dimmed backdrop | Top-left `#btn-main-sidebar-toggle` inside `#content-pane` | Switches freely between `Work` and `Research` |
| **`chrome`** | `false` | `work` | **Overlay Drawer (up to 75%)** (`width: min(75%, 340px); min-width: min(180px, 75%); max-width: 75%;`) with dimmed backdrop | Top-left `#btn-main-sidebar-toggle` inside `#content-pane` | Switches freely between `Work` and `Research` |

### 1.1 Mobile Research-Only & Future Remote Cockpit Rule

* Mobile (`data-host="mobile"`) has **no local Work agent** (`tools::shell`, local workspace filesystem, MCP, and channels are omitted on mobile builds).
* Locally, Mobile operates strictly in **`Research`** mode (`mode === "research"`).
* **Planned Future Behavior:** Switching to `Work` on Mobile will navigate to an empty-state **Remote Cockpit** screen prompting the user to connect to a paired Desktop / VS Code host over WebSocket (`remote.*`).
* **Current Dummy UI Behavior (`canSwitchModeOnHost` in [state.ts](../../apps/ui/src/ts/shared/state.ts)):** Selecting `Work` in the Mobile `Operon Research >` dropdown intentionally **does nothing** (closes the dropdown and keeps `activeMode === "research"`) until the Remote Cockpit empty-state UI is built.

---

## 2. File & Module Layout

| Layer | File | Responsibility |
| :--- | :--- | :--- |
| **HTML** | [apps/ui/src/index.html](../../apps/ui/src/index.html) | `#left-sidebar` (mode heading, actions, sections, profile dropup), `#drawer-backdrop`, `#content-pane` top-left toggle |
| **Tokens** | [apps/ui/src/css/shared/tokens.css](../../apps/ui/src/css/shared/tokens.css) | `--sidebar-width`, `--drawer-mobile-width`, `--mode-research-color: #4da3ff` |
| **Sidebar CSS** | [apps/ui/src/css/left-sidebar/sidebar.css](../../apps/ui/src/css/left-sidebar/sidebar.css) | OLED monochrome + Liquid Glass styles and `[data-host]` docked / push-drawer / overlay rules |
| **Dialog CSS/TS** | [dialog.css](../../apps/ui/src/css/shared/dialog.css) & [dialog.ts](../../apps/ui/src/ts/shared/dialog.ts) | Liquid Glass `showConfirmDialog`, `showPromptDialog`, `showSelectDialog` modals |
| **Tooltip CSS/TS** | [tooltip.css](../../apps/ui/src/css/shared/tooltip.css) & [tooltip.ts](../../apps/ui/src/ts/shared/tooltip.ts) | Liquid Glass hover tooltips replacing native WebView `title` popups (clamped & shortcut-badged) |
| **Controller** | [apps/ui/src/ts/left-sidebar/sidebar.ts](../../apps/ui/src/ts/left-sidebar/sidebar.ts) | Mode dropdown, search, safe DOM rendering, `...` context menu, Google profile dropup, resize |
| **State & Grouping** | [apps/ui/src/ts/left-sidebar/state.ts](../../apps/ui/src/ts/left-sidebar/state.ts) | `buildSidebarRenderModel` grouping (`Projects`, `Chats`/`Research`, `WhatsApp`, `Telegram`) |
| **Swipe Physics** | [apps/ui/src/ts/left-sidebar/drawerGesture.ts](../../apps/ui/src/ts/left-sidebar/drawerGesture.ts) | Mobile push-drawer horizontal swipe tracking & velocity/midpoint snap math |
| **RPC Adapter** | [apps/ui/src/ts/left-sidebar/ipc.ts](../../apps/ui/src/ts/left-sidebar/ipc.ts) | Typed wrappers over `getRpc().call(...)` for `session.*` and `auth.*` |
| **Assets** | `apps/ui/src/assets/icons/left-sidebar/` | Bundled monochrome mask SVGs (`automation.svg`, `library.svg`, `connectors.svg`, `sign-out.svg`, `pin.svg`, `pencil.svg`, `trash.svg`, `git-fork.svg`, `share.svg`, `folder-input.svg`) plus full-color brand SVGs (`google.svg`, `connector-whatsapp.svg`, `connector-telegram.svg`) |

---

## 3. Sidebar Header (`Operon Work ⌄` / `Operon Research ⌄` + Icon Actions)

* Located at the top of `#left-sidebar` inside `.sidebar-mode-header`, laid out as a horizontal flex row (`justify-content: space-between`):
  * **Left — Heading Mode Dropdown (`#btn-sidebar-mode`):**
    * Heading typography (`17px`, weight `700`, tight `-0.02em` tracking) so `Operon <Mode>` reads as a primary heading, with a frameless trigger (no hover pill/border container box).
    * **`Operon`** text always renders in `#FFFFFF` (`--text-primary`).
    * Active mode label (`#sidebar-mode-label`):
      * **`Work`:** Renders in gray (`--text-secondary`, `#979797`).
      * **`Research`:** Renders in blue (`--mode-research-color`, `#4da3ff`)—an intentional exception to the monochrome palette in [UI-PREFERANCES.md](../UI-PREFERANCES.md).
    * Followed immediately beside the heading text by a downward chevron (`chevron-down.svg`) that rotates `180deg` when `#sidebar-mode-dropdown` opens.
    * Clicking `#btn-sidebar-mode` opens a **Liquid Glass** dropdown (`Work`, `Research`) with a checkmark (`settings/check.svg`) beside the active mode.
    * Both the Left Sidebar heading and the Desktop Titlebar `Mode` menu subscribe to `appState`, keeping checkmarks and labels synchronized automatically.
  * **Right — Header Icon Buttons (`.sidebar-header-actions`):**
    * **`New conversation` (`#btn-new-chat`):** Icon-only `30px × 30px` button (`edit.svg`, also `Ctrl+N`) placed directly to the left of Search; creates a new session in the active mode (`session.create`) and selects it.
    * **`Search` (`#btn-sidebar-search`):** Icon-only `30px × 30px` button (`search.svg`) aligned at the top-right edge; toggles `#sidebar-search-container` open/closed and reflects active state via `.active` / `aria-expanded`.

---

## 4. Top Actions, Scrollable Sections & `...` Context Menu

### 4.1 Top Actions (`.sidebar-top`) & Inline Search Input
All top action rows share the same flat `.sidebar-top-action-btn` styling, and all text labels inside `#left-sidebar` enforce single-line rendering (`white-space: nowrap; overflow: hidden; text-overflow: ellipsis;`) so narrow widths never wrap labels onto two lines.

1. **Expandable Search Bar (`#sidebar-search-container`):** Hidden (`hidden`) until the header `#btn-sidebar-search` button is clicked; focuses `#sidebar-search-input` for case-insensitive filtering across titles, workspaces, and channels, and collapses back on `#btn-search-clear`, `Escape`, toggle re-click, or empty blur.
2. **`Schedule` (`#btn-sidebar-schedule`):** Opens the scheduled tasks / cron panel (`appState.toggleAutomation()`). Hidden when `activeMode === "research"` as well as on `mobile` and `vscode` hosts (see [UI-ARCHITECTURE-AND-MOCKING.md](../UI-ARCHITECTURE-AND-MOCKING.md) §5).
3. **`Library` (`#btn-sidebar-library`):** Opens/toggles the artifact & file library view (`appState.toggleLibrary()`), using Lucide `library.svg`.
4. **`Connectors` (`#btn-sidebar-connectors`):** Opens/toggles the connectors/integrations view (`appState.toggleConnectors()`), using Lucide `connectors.svg` (`plug.svg`).

### 4.2 Mode- & Surface-Scoped Sections & Inline Section Chevrons
Each collapsible section header (`.section-header`) places its collapse chevron (`chevron-down.svg`) immediately to the **right** of the section label text (`Projects ⌄ 0`, `Chats ⌄ 0`, `Research ⌄ 0`, `WhatsApp ⌄ 0`, `Telegram ⌄ 0`) rather than pinned to the far right edge, with per-section quick-action icons (such as `+` New Project) aligned on the far right.

* **In `Research` mode:** Displays `Research` threads (`res_*`) inside `#section-chats` (Projects, Messaging Channels, and `Schedule` remain hidden).
* **In `Work` mode:**
  * **`Projects` (`#section-projects`):** Groups Work sessions with a non-null `workspace_dir` by leaf folder name (`extractWorkspaceFolderName`), with per-project `New Conversation` and `+` Add Project modal (`showPromptDialog`). Hidden on `mobile`.
  * **`Chats` (`#section-chats`):** Standalone Work sessions (`channel === null && workspace_dir === null`).
  * **`WhatsApp` & `Telegram` (`#section-whatsapp`, `#section-telegram`):** Shown on `desktop` when matching channel sessions exist; hidden on `mobile`, `vscode`, and `chrome`.

### 4.3 Session `...` Context Menu & Liquid Glass Modals
Hovering or activating a conversation row (always visible on touch `mobile`) reveals `more-vertical.svg`, opening `.session-context-menu` with all prototype actions adapted to Operon's JSON-RPC 2.0 contract:
* **Share:** Copies the `session.id` to clipboard.
* **Rename:** Opens Liquid Glass `showPromptDialog` and calls `session.rename`.
* **Pin / Unpin:** Calls `session.pin` (`pinned` sessions sort first).
* **Move to...** *(Work non-channel sessions)*: Opens Liquid Glass `showSelectDialog` (`[Standalone Chat]` or any existing project workspace) and calls `session.move`.
* **Fork:** Calls `session.fork` and selects the new sibling session.
* **Delete** *(Semantic Red `--danger-base`)*: Opens Liquid Glass `showConfirmDialog` (`isDanger: true`) and calls `session.delete`.

---

## 5. Google Auth / Profile Footer & Dropup

Located at the bottom of `#left-sidebar` (`.sidebar-bottom`), replacing the prototype's static Settings button:

1. **Signed Out (`authAccount === null`):**
   * Renders `#btn-sidebar-auth`: full-color Google `"G"` icon (`left-sidebar/google.svg`, rendered via `background-image` rather than `mask-image`) + `Sign-In/Up with Google`.
   * Clicking invokes `auth.signin` via `getRpc()`. Under `?mock=1` (`mockTransport.ts`), this immediately activates the dummy signed-in Google account (`Alex Mercer`, `alex.mercer@operon.dev`, using a strict-CSP-safe `data:image/svg+xml` avatar).
2. **Signed In (`authAccount !== null`):**
   * Renders `#btn-sidebar-profile` showing the user's circular avatar image, display name, and email.
   * Clicking opens `#sidebar-profile-dropup` (Liquid Glass dropup positioned directly above `.sidebar-bottom` via `bottom: calc(100% + 6px)`):
     * **Settings** (`settings.svg` + `Ctrl+,` badge hidden on mobile) $\rightarrow$ opens Settings (`appState.setSettingsOpen(true)`).
     * **Sign Out** (`sign-out.svg`, styled with semantic danger red) $\rightarrow$ invokes `auth.signout` via `getRpc()`, returning the footer to `Sign-In/Up with Google`.

---

## 6. Mobile Push-Drawer Gesture Physics (`drawerGesture.ts`)

Modeled directly on `PushDrawerScaffold.kt` (`D:\Nexus\Nexus Parent`):

* Both `#left-sidebar` (`translateX((progress - 1) * 100%)`) and `#content-pane` (`translateX(progress * drawerWidth)`) animate in lockstep via `--drawer-progress` (`0..1`) with `260ms cubic-bezier(0.22, 1, 0.36, 1)`.
* Vertical scrolling (`touch-action: pan-y`) takes precedence unless horizontal motion passes `shouldClaimHorizontalSwipe` (`|dx| >= 10px && |dx| > |dy| * 1.15`).
* While dragging (`.is-dragging`), CSS transitions disable for 1:1 finger tracking.
* On `pointerup`, `resolveDrawerSnapTarget` opens if `velocity > 420 px/s`, closes if `velocity < -420 px/s`, or snaps using the `0.45` width threshold.
* Tapping the pushed `#content-pane` (`#drawer-backdrop`, transparent with zero dim scrim) closes the drawer.
