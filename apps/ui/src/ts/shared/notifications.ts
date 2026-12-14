/**
 * Cross-host OS/UI notification dispatcher (`apps/ui/src/ts/shared/notifications.ts`).
 *
 * Routes permission-request and response-complete alerts through the unified
 * `shell.notify` JSON-RPC method so each host surface (Desktop Tauri, Mobile,
 * VS Code, Chrome, or browser preview) delivers a native notification when
 * enabled in `config.json -> behavior`.
 */

import { getRpc } from "./rpc.js";
import { appState } from "./state.js";
import type { RpcOkResult, ShellNotifyKind } from "./types.js";

/** Dispatches a host notification via `shell.notify`, falling back silently on unsupported previews. */
export async function sendHostNotification(
  title: string,
  body: string,
  kind: ShellNotifyKind,
): Promise<void> {
  try {
    await getRpc().call<RpcOkResult>("shell.notify", { title, body, kind });
  } catch {
    // Fallback to browser Notification API if running in a standalone web preview.
    if (typeof Notification !== "undefined" && Notification.permission === "granted") {
      try {
        new Notification(title, { body });
      } catch {
        // Ignore notification errors in restricted webviews.
      }
    }
  }
}

/** Notifies the user when a tool or out-of-bounds directory prompt requires manual approval. */
export function notifyPermissionRequest(tool: string, target: string): void {
  if (!appState.getBehaviorPreferences().notifyOnPermissionRequest) {
    return;
  }
  const cleanTarget = target.trim();
  const body = cleanTarget
    ? `${tool} requests approval for ${cleanTarget}`
    : `${tool} requires your approval to proceed`;
  void sendHostNotification("Operon Approval Required", body, "permission_request");
}

/** Notifies the user when an assistant response finishes streaming. */
export function notifyResponseComplete(sessionTitle?: string): void {
  if (!appState.getBehaviorPreferences().notifyOnResponseComplete) {
    return;
  }
  const body = sessionTitle?.trim()
    ? `Response finished in "${sessionTitle.trim()}"`
    : "Operon finished generating a response";
  void sendHostNotification("Operon Response Complete", body, "response_complete");
}
