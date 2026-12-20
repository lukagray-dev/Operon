/**
 * Floating Tool Approval & Out-of-Bounds Directory Bar
 * (`apps/ui/src/ts/main-content/permission/permission.ts`).
 *
 * Mounts inside `#floating-permission-panel` above `#input-shell`:
 * - Standard `ApprovalRequired`: renders `Deny` (--danger-*) and `Allow` (monochrome CTA).
 * - Owner `OutOfBoundsDirPrompt`: renders 3 choices per `docs/PERMISSION-and-TOOLS.md`
 *   (`Deny`, `Allow Once`, `Allow & Add to Allowlist`).
 * - Respects `appState.getAutoApprove()` for standard `ApprovalRequired` events
 *   (never bypassing `OutOfBoundsDirPrompt` silently).
 */

import { notifyPermissionRequest } from "../../shared/notifications.js";
import { appState } from "../../shared/state.js";
import type { ApprovalDecision } from "../../shared/types.js";
import { respondToApprovalIpc } from "../messages/shared/ipc.js";
import type { ApprovalPromptKind, PendingApprovalPrompt } from "./types.js";

const pendingBySession = new Map<string, PendingApprovalPrompt>();

/** Maps canonical tool names + arguments to concise human action & target labels. */
export function formatApprovalDisplayInfo(
  tool: string,
  path?: string | null,
  argsJson?: string | null,
): { displayAction: string; displayTarget: string } {
  let target = "";
  if (path && path.trim().length > 0) {
    target = path.split(/[/\\]/).pop() || path;
  } else if (argsJson && argsJson.trim().length > 0) {
    try {
      const parsed = JSON.parse(argsJson) as Record<string, unknown>;
      if (typeof parsed.command === "string") {
        target = parsed.command.trim();
      } else if (Array.isArray(parsed.paths) && parsed.paths.length > 0) {
        const first = String(parsed.paths[0]);
        target = first.split(/[/\\]/).pop() || first;
      } else if (typeof parsed.path === "string") {
        target = parsed.path.split(/[/\\]/).pop() || parsed.path;
      } else if (typeof parsed.file === "string") {
        target = parsed.file.split(/[/\\]/).pop() || parsed.file;
      } else if (typeof parsed.url === "string" && parsed.url.trim().length > 0) {
        target = parsed.url.trim();
      } else if (typeof parsed.ref === "string" && parsed.ref.trim().length > 0) {
        target = `[${parsed.ref.trim().replace(/^\[|\]$/g, "")}]`;
      } else if (Array.isArray(parsed.fields)) {
        target = `${parsed.fields.length} field${parsed.fields.length === 1 ? "" : "s"}`;
      } else if (typeof parsed.action === "string" && parsed.action.trim().length > 0) {
        target = parsed.action.trim();
      } else if (typeof parsed.direction === "string" && parsed.direction.trim().length > 0) {
        target = parsed.direction.trim();
      }
    } catch {
      // Ignore malformed JSON.
    }
  }

  const n = tool.toLowerCase();
  let displayAction = `run ${tool}`;
  if (n === "edit_file" || n === "write_file" || n === "memory_edit" || n === "memory_write") {
    displayAction = "modify";
  } else if (n === "read_file" || n === "read_files" || n === "memory_read" || n === "view_media") {
    displayAction = "read";
  } else if (n === "list_dir" || n === "glob_search" || n === "grep_search") {
    displayAction = "inspect";
  } else if (n === "run_command") {
    displayAction = "execute";
  } else if (n.startsWith("browser_")) {
    displayAction = "control browser via";
  }

  return { displayAction, displayTarget: target };
}

/** Registers and displays a pending approval or OOB directory prompt for `sessionId`. */
export function handleApprovalPromptEvent(
  sessionId: string,
  kind: ApprovalPromptKind,
  requestId: string,
  tool: string,
  path: string | null,
  reason: string,
  argsJson: string,
): void {
  if (kind === "tool_approval" && appState.getAutoApprove()) {
    void respondToApprovalIpc(sessionId, requestId, "allow").catch((err) => {
      console.warn("[Permission] Auto-approve failed:", err);
    });
    return;
  }

  const { displayAction, displayTarget } = formatApprovalDisplayInfo(tool, path, argsJson);
  notifyPermissionRequest(tool, displayTarget);
  pendingBySession.set(sessionId, {
    request_id: requestId,
    session_id: sessionId,
    kind,
    tool,
    path,
    reason,
    args_json: argsJson,
    displayAction,
    displayTarget,
  });

  if (appState.getActiveSessionId() === sessionId) {
    renderPendingApprovalForSession(sessionId);
  }
}

/** Clears any pending approval prompt for `sessionId` (e.g. on Done/Cancelled/Response). */
export function clearApprovalForSession(sessionId: string): void {
  if (!pendingBySession.has(sessionId)) {
    return;
  }
  pendingBySession.delete(sessionId);
  if (appState.getActiveSessionId() === sessionId) {
    hideApprovalPanel();
  }
}

/** Synchronizes `#floating-permission-panel` when switching active sessions. */
export function renderPendingApprovalForSession(sessionId: string | null): void {
  if (!sessionId) {
    hideApprovalPanel();
    return;
  }
  const pending = pendingBySession.get(sessionId);
  if (!pending) {
    hideApprovalPanel();
    return;
  }

  const panel = document.getElementById("floating-permission-panel");
  if (!panel) {
    return;
  }

  panel.replaceChildren();
  panel.classList.toggle("is-oob", pending.kind === "oob_directory");

  const left = document.createElement("div");
  left.className = "permission-left-group";

  const icon = document.createElement("span");
  icon.className = `ui-icon ${
    pending.kind === "oob_directory" ? "icon-permission-oob" : "icon-permission-lock"
  }`;
  icon.setAttribute("aria-hidden", "true");
  left.appendChild(icon);

  const textGroup = document.createElement("div");
  textGroup.className = "permission-text-stack";

  const headline = document.createElement("div");
  headline.className = "permission-desc-text";

  const prefix = document.createElement("span");
  prefix.textContent =
    pending.kind === "oob_directory"
      ? `Out-of-bounds directory access (${pending.tool}): `
      : `Operon wants to ${pending.displayAction} `;
  headline.appendChild(prefix);

  if (pending.displayTarget) {
    const chip = document.createElement("span");
    chip.className = "perm-target-chip";
    chip.textContent = pending.displayTarget;
    if (pending.path) {
      chip.setAttribute("data-tooltip", pending.path);
    }
    headline.appendChild(chip);
  }

  textGroup.appendChild(headline);

  if (pending.reason) {
    const reasonEl = document.createElement("div");
    reasonEl.className = "permission-reason-text";
    reasonEl.textContent = pending.reason;
    textGroup.appendChild(reasonEl);
  }

  left.appendChild(textGroup);
  panel.appendChild(left);

  const actions = document.createElement("div");
  actions.className = "permission-actions-group";

  const submitDecision = async (decision: ApprovalDecision): Promise<void> => {
    actions.querySelectorAll("button").forEach((btn) => {
      btn.disabled = true;
    });
    try {
      await respondToApprovalIpc(pending.session_id, pending.request_id, decision);
      pendingBySession.delete(pending.session_id);
      hideApprovalPanel();
    } catch (err) {
      console.warn("[Permission] Failed to respond:", err);
      actions.querySelectorAll("button").forEach((btn) => {
        btn.disabled = false;
      });
    }
  };

  const denyBtn = document.createElement("button");
  denyBtn.type = "button";
  denyBtn.className = "btn-perm-deny";
  denyBtn.textContent = "Deny";
  denyBtn.addEventListener("click", () => {
    void submitDecision("deny");
  });
  actions.appendChild(denyBtn);

  if (pending.kind === "oob_directory") {
    const allowOnceBtn = document.createElement("button");
    allowOnceBtn.type = "button";
    allowOnceBtn.className = "btn-perm-secondary";
    allowOnceBtn.textContent = "Allow Once";
    allowOnceBtn.addEventListener("click", () => {
      void submitDecision("allow_once");
    });
    actions.appendChild(allowOnceBtn);

    const allowAddBtn = document.createElement("button");
    allowAddBtn.type = "button";
    allowAddBtn.className = "btn-perm-allow";
    allowAddBtn.textContent = "Allow & Add to Allowlist";
    allowAddBtn.addEventListener("click", () => {
      void submitDecision("allow_and_add");
    });
    actions.appendChild(allowAddBtn);
  } else {
    const allowBtn = document.createElement("button");
    allowBtn.type = "button";
    allowBtn.className = "btn-perm-allow";
    allowBtn.textContent = "Allow";
    allowBtn.addEventListener("click", () => {
      void submitDecision("allow");
    });
    actions.appendChild(allowBtn);
  }

  panel.appendChild(actions);
  panel.hidden = false;
}

export function hideApprovalPanel(): void {
  const panel = document.getElementById("floating-permission-panel");
  if (!panel) {
    return;
  }
  panel.hidden = true;
  panel.replaceChildren();
}
