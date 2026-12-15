/**
 * Pure state & layout helpers for the Main Content Topbar (`apps/ui/src/ts/main-content/topbar/state.ts`).
 *
 * Kept 100% DOM-free so surface rules, Markdown formatting, and menu clamping math
 * can be exhaustively unit-tested in Node without a browser.
 */

import type { AppStateSnapshot } from "../../shared/state.js";
import type { SessionBundle, SessionMode, SessionSummary } from "../../shared/types.js";
import type { FloatingMenuCoords, TopbarDisplayModel } from "./types.js";

const VIEWPORT_MARGIN_PX = 8;

/**
 * Computes the complete topbar presentation model for the active surface and session.
 *
 * Surface rules:
 * - `desktop`: Left shows session title (nothing when idle); Right shows `•••`, Share,
 *   Summary, and Right Sidebar when open, or only Right Sidebar when no session is open.
 * - `mobile`: Center capsule shows `Operon <Mode>` when idle or the session title when open;
 *   Right capsule shows `Settings` + `New Chat` when idle, or `•••` + `New Chat` when open.
 * - `vscode`: Left shows sidebar toggle + session title when open; Right shows `•••`
 *   (when open) and Right Sidebar (New Conversation & Settings live in VS Code's view
 *   titlebar, and Summary / Open in are omitted from `•••`).
 * - `chrome`: Left shows sidebar toggle + session title when open; Right shows `•••`
 *   (when open), Settings, New Chat, and Right Sidebar, moving Share & Summary into `•••`.
 */
export function buildTopbarDisplayModel(
  snapshot: AppStateSnapshot,
  sessions: SessionSummary[],
): TopbarDisplayModel {
  const activeSession =
    snapshot.activeSessionId !== null
      ? (sessions.find((item) => item.id === snapshot.activeSessionId) ?? null)
      : null;

  const hasActiveSession = activeSession !== null;
  const host = snapshot.hostKind;
  const isMobile = host === "mobile";
  const isDesktop = host === "desktop";
  const isVsCode = host === "vscode";
  const isResearchMode = snapshot.activeMode === "research";
  const isWorkSession = !isResearchMode && activeSession?.mode === "work";
  const canShowSummary =
    hasActiveSession &&
    isWorkSession &&
    (isDesktop || (isMobile && snapshot.remoteStatus.connected));

  return {
    hostKind: host,
    activeMode: snapshot.activeMode,
    activeSession,
    hasActiveSession,
    sessionTitle: activeSession ? activeSession.title : "",
    mobileModeLabel: isResearchMode ? "Research" : "Work",
    isResearchMode,

    showLeftTitle: !isMobile && hasActiveSession,
    showMobileModeTitle: isMobile && !hasActiveSession,
    showMobileSessionTitle: isMobile && hasActiveSession,
    showMoreButton: hasActiveSession,
    // On Mobile, when no session is open, Capsule 3 hosts Settings alongside New Chat.
    // On Chrome, Settings and New Chat live in the topbar; VS Code hosts them in its own view titlebar.
    showSettingsButton: isMobile ? !hasActiveSession : !isDesktop && !isVsCode,
    showNewChatButton: !isDesktop && !isVsCode,
    showShareButton: isDesktop && hasActiveSession,
    // Summary Panel is Work-only on Desktop and connected Mobile Remote Cockpit.
    showSummaryButton: isDesktop && canShowSummary,
    showRightSidebarButton: !isMobile,

    summaryActive: canShowSummary && snapshot.overviewOpen,
    rightSidebarActive: snapshot.rightSidebarOpen,

    // Anything excluded from a surface's topbar moves into that surface's `•••` menu
    // (VS Code and Chrome omit Summary; Research mode omits Summary everywhere).
    overflowShareInMore: !isDesktop && hasActiveSession,
    overflowSummaryInMore: isMobile && canShowSummary,
    overflowRightSidebarInMore: isMobile && hasActiveSession,
    overflowSettingsInMore: isMobile && hasActiveSession,

    canCopyWorkingDir: !isMobile && Boolean(activeSession?.workspace_dir),
    canOpenIn: !isMobile && !isVsCode,
    canOpenWorkspaceTargets: !isMobile && !isVsCode && Boolean(activeSession?.workspace_dir),
    canMoveToProject:
      !isMobile &&
      activeSession !== null &&
      activeSession.mode === "work" &&
      activeSession.connector_id === null,
  };
}

/**
 * Resolves mode & project workspace for top-level "New Conversation" triggers
 * (VS Code titlebar `+`, Chrome/Mobile topbar New Chat, and Sidebar top New Chat):
 * - Research mode: always starts a non-project Research thread (`workspaceDir: null`).
 * - VS Code Work mode: starts under the currently open VS Code folder (`hostWorkspaceDir`),
 *   or a non-project chat (`null`) when no folder is open in VS Code.
 * - Desktop / Chrome / Mobile Work mode: always starts a non-project chat (`null`);
 *   only a Project card's `+` button or `Open Project` starts a project-specific session.
 */
export function resolveTopbarNewChatTarget(
  snapshot: AppStateSnapshot,
  _sessions: SessionSummary[],
): { mode: SessionMode; workspaceDir: string | null } {
  if (snapshot.activeMode === "research") {
    return { mode: "research", workspaceDir: null };
  }

  return {
    mode: "work",
    workspaceDir: snapshot.hostKind === "vscode" ? (snapshot.hostWorkspaceDir ?? null) : null,
  };
}

/** Formats a canonical Operon session deeplink URI for clipboard sharing. */
export function buildSessionDeeplink(sessionId: string): string {
  return `operon://session/${sessionId}`;
}

/**
 * Serializes a loaded `SessionBundle` into clean Markdown for `Copy as Markdown`.
 * Preserves conversation turns, tool invocations, citations/sources, and todos.
 */
export function formatSessionAsMarkdown(bundle: SessionBundle): string {
  const lines: string[] = [];
  lines.push(`# ${bundle.title}`);
  lines.push("");
  lines.push(`- **Session ID:** \`${bundle.id}\``);
  lines.push(`- **Mode:** ${bundle.mode === "research" ? "AI Research" : "Work"}`);
  if (bundle.workspace_dir) {
    lines.push(`- **Workspace:** \`${bundle.workspace_dir}\``);
  }
  lines.push("");

  for (const message of bundle.messages) {
    if (message.kind === "turn_timestamp") {
      continue;
    }
    if (message.kind === "compaction") {
      lines.push("---");
      lines.push("*Context Compacted*");
      lines.push("---");
      lines.push("");
      continue;
    }

    const heading =
      message.role === "user"
        ? "## User"
        : message.role === "assistant"
          ? "## Assistant"
          : "## System";
    lines.push(heading);
    lines.push("");

    for (const block of message.content) {
      switch (block.type) {
        case "text":
          if (block.text.trim()) {
            lines.push(block.text.trim());
            lines.push("");
          }
          break;
        case "thinking":
          if (block.text.trim()) {
            lines.push(`> *Reasoning:* ${block.text.trim()}`);
            lines.push("");
          }
          break;
        case "tool_use":
          lines.push(`- **Tool Call:** \`${block.name}\``);
          break;
        case "tool_result":
          lines.push(`- **Tool Result (${block.name}):** ${block.is_error ? "Error" : "OK"}`);
          break;
        case "media_ref":
          lines.push(`- **Attachment:** \`${block.filename}\` (${block.mime_type})`);
          break;
      }
    }
  }

  if (bundle.sources && bundle.sources.length > 0) {
    lines.push("## Sources");
    lines.push("");
    for (const source of bundle.sources) {
      lines.push(`${source.index}. [${source.title}](${source.url})`);
    }
    lines.push("");
  }

  if (bundle.todos && bundle.todos.length > 0) {
    lines.push("## Tasks");
    lines.push("");
    for (const todo of bundle.todos) {
      const box = todo.status === "completed" ? "x" : " ";
      lines.push(`- [${box}] ${todo.content}`);
    }
    lines.push("");
  }

  return lines.join("\n").trim() + "\n";
}

/** Computes viewport-clamped `(left, top)` below an anchor button, right-aligned when possible. */
export function computeDropdownCoordinates(
  anchorRect: { left: number; right: number; bottom: number; top: number },
  menuWidth: number,
  menuHeight: number,
  viewportWidth: number,
  viewportHeight: number,
  margin: number = VIEWPORT_MARGIN_PX,
): FloatingMenuCoords {
  const preferredLeft = anchorRect.right - menuWidth;
  const maxLeft = Math.max(margin, viewportWidth - menuWidth - margin);
  const left = Math.round(Math.max(margin, Math.min(maxLeft, preferredLeft)));

  const preferredTop = anchorRect.bottom + 6;
  const maxTop = Math.max(margin, viewportHeight - menuHeight - margin);
  const top = Math.round(Math.max(margin, Math.min(maxTop, preferredTop)));

  return { left, top };
}

/**
 * Computes viewport-clamped coordinates for cascading `Copy >` / `Open in >` submenus.
 *
 * Prefers opening cleanly to the **left** of the parent dropdown (matching the reference
 * screenshots), falling back to the right or overlapping safely when the viewport is narrow
 * (such as Chrome's side panel or Mobile).
 */
export function computeSubmenuCoordinates(
  parentItemRect: { top: number; bottom: number },
  parentMenuRect: { left: number; right: number },
  submenuWidth: number,
  submenuHeight: number,
  viewportWidth: number,
  viewportHeight: number,
  margin: number = VIEWPORT_MARGIN_PX,
): FloatingMenuCoords {
  const gap = 6;
  const leftCandidate = parentMenuRect.left - submenuWidth - gap;
  const rightCandidate = parentMenuRect.right + gap;

  let left: number;
  if (leftCandidate >= margin) {
    left = leftCandidate;
  } else if (rightCandidate + submenuWidth <= viewportWidth - margin) {
    left = rightCandidate;
  } else {
    const maxLeft = Math.max(margin, viewportWidth - submenuWidth - margin);
    left = Math.max(margin, Math.min(maxLeft, parentMenuRect.left - 12));
  }

  const maxTop = Math.max(margin, viewportHeight - submenuHeight - margin);
  const top = Math.round(Math.max(margin, Math.min(maxTop, parentItemRect.top - 4)));

  return { left: Math.round(left), top };
}
