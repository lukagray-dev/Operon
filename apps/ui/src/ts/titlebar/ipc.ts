/**
 * Titlebar JSON-RPC 2.0 adapter (`apps/ui/src/ts/titlebar/ipc.ts`).
 *
 * Every feature module routes host and backend calls exclusively through
 * `getRpc()` from `../shared/rpc.js`—never touching `__TAURI_INTERNALS__`,
 * `acquireVsCodeApi`, or `chrome.runtime` directly.
 *
 * On Tauri Desktop, `apps/tauri/src-tauri/src/lib.rs` intercepts `window.*`
 * and `shell.open_external` directly on the native `WebviewWindow` / `AppHandle`
 * before forwarding engine calls (`session.*`) to the `operon` daemon.
 * In browser previews with `?mock=1`, `mockTransport.ts` handles all of them.
 */

import { openHostLink } from "../shared/links.js";
import { getRpc } from "../shared/rpc.js";
import { appState } from "../shared/state.js";
import type {
  RpcOkResult,
  SessionCreateResult,
  SessionMode,
  SessionSummary,
  WindowMaximizedResult,
} from "../shared/types.js";

/** Minimizes the Desktop application window to the OS taskbar/dock. */
export async function minimizeWindowIpc(): Promise<void> {
  await getRpc().call<RpcOkResult>("window.minimize");
}

/** Toggles between maximized and restored window states, returning the new boolean state. */
export async function toggleMaximizeWindowIpc(): Promise<boolean> {
  const result = await getRpc().call<WindowMaximizedResult>("window.toggle_maximize");
  return result.maximized;
}

/** Queries whether the Desktop application window is currently maximized. */
export async function isWindowMaximizedIpc(): Promise<boolean> {
  const result = await getRpc().call<WindowMaximizedResult>("window.is_maximized");
  return result.maximized;
}

/** Closes the Desktop application window (or hides to tray if configured). */
export async function closeWindowIpc(): Promise<void> {
  await getRpc().call<RpcOkResult>("window.close");
}

/** Begins native OS window dragging from the custom titlebar spacer. */
export async function startWindowDraggingIpc(): Promise<void> {
  await getRpc().call<RpcOkResult>("window.start_dragging");
}

/** Exits the Desktop application process cleanly. */
export async function exitApplicationIpc(): Promise<void> {
  await getRpc().call<RpcOkResult>("window.exit");
}

/** Opens a validated external HTTPS URL in the user's default browser. */
export async function openExternalUrlIpc(url: string): Promise<void> {
  await openHostLink(url);
}

/** Creates a new Work or AI Research session via the canonical `session.create` RPC. */
export async function createNewSessionIpc(
  mode: SessionMode,
  workspaceDir: string | null = null,
): Promise<SessionSummary> {
  const result = await getRpc().call<SessionCreateResult>("session.create", {
    mode,
    workspace_dir: mode === "research" ? null : workspaceDir,
    host: appState.getHostKind(),
  });
  appState.setAutoApprove(appState.getBehaviorPreferences().globalAutoApproveDefault);
  return result.session;
}
