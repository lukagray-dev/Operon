/**
 * Liquid Glass `•••` Overflow Menu & Cascading Submenus (`Copy >`, `Open in >`)
 * for the Main Content Topbar (`apps/ui/src/ts/main-content/topbar/menu.ts`).
 *
 * Strictly uses `document.createElement` + `textContent` (zero `innerHTML` interpolation)
 * and routes every backend/clipboard action through `topbar/ipc.ts`.
 */

import { buildSidebarRenderModel, sidebarState } from "../../left-sidebar/state.js";
import { refreshSidebarContent } from "../../left-sidebar/sidebar.js";
import { showConfirmDialog, showPromptDialog, showSelectDialog } from "../../shared/dialog.js";
import { appState } from "../../shared/state.js";
import type { OpenInTarget, SessionSummary } from "../../shared/types.js";
import {
  archiveSessionIpc,
  deleteSessionIpc,
  forkSessionIpc,
  getSessionBundleIpc,
  moveSessionIpc,
  openInAppIpc,
  openNewWindowIpc,
  pinSessionIpc,
  renameSessionIpc,
} from "./ipc.js";
import {
  buildSessionDeeplink,
  computeDropdownCoordinates,
  computeSubmenuCoordinates,
  formatSessionAsMarkdown,
} from "./state.js";
import type { OpenInAppDescriptor, TopbarDisplayModel, TopbarSubmenuKind } from "./types.js";

const OPEN_IN_APPS: readonly OpenInAppDescriptor[] = [
  { target: "vscode", label: "VS Code", iconClass: "icon-topbar-vscode" },
  { target: "antigravity", label: "Antigravity", iconClass: "icon-topbar-antigravity" },
  { target: "explorer", label: "File Explorer", iconClass: "icon-topbar-explorer" },
  { target: "terminal", label: "Terminal", iconClass: "icon-topbar-terminal" },
];

interface TopbarMenuEntryOptions {
  label: string;
  iconClass: string;
  shortcut?: string;
  hasSubmenu?: boolean;
  isDanger?: boolean;
  isChecked?: boolean;
  disabled?: boolean;
  onClick?: () => void;
}

let activeMenuEl: HTMLElement | null = null;
let activeSubmenuEl: HTMLElement | null = null;
let activeSubmenuKind: TopbarSubmenuKind | null = null;
let activeAnchorBtn: HTMLElement | null = null;
let activeMenuContext: { session: SessionSummary; model: TopbarDisplayModel } | null = null;

/** Writes text safely to the system clipboard when available in the current host WebView. */
export async function writeClipboardText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
  }
}

/** Returns whether the Topbar `•••` dropdown menu is currently open. */
export function isTopbarMenuOpen(): boolean {
  return activeMenuEl !== null;
}

/** Closes any open Topbar `•••` dropdown and cascading submenu cleanly. */
export function dismissTopbarMenus(): void {
  if (activeSubmenuEl) {
    activeSubmenuEl.remove();
    activeSubmenuEl = null;
  }
  activeSubmenuKind = null;

  if (activeMenuEl) {
    activeMenuEl.remove();
    activeMenuEl = null;
  }

  if (activeAnchorBtn) {
    activeAnchorBtn.classList.remove("active");
    activeAnchorBtn.setAttribute("aria-expanded", "false");
    activeAnchorBtn = null;
  }

  activeMenuContext = null;
}

function dismissSubmenuOnly(): void {
  if (activeSubmenuEl) {
    activeSubmenuEl.remove();
    activeSubmenuEl = null;
  }
  activeSubmenuKind = null;
  if (activeMenuEl) {
    for (const item of activeMenuEl.querySelectorAll(".is-submenu-open")) {
      item.classList.remove("is-submenu-open");
    }
  }
}

function createMenuButton(options: TopbarMenuEntryOptions): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "topbar-menu-item";
  btn.setAttribute("role", "menuitem");
  if (options.isDanger) {
    btn.classList.add("danger");
  }
  if (options.isChecked) {
    btn.classList.add("is-checked");
  }
  if (options.disabled) {
    btn.disabled = true;
  }

  const main = document.createElement("span");
  main.className = "topbar-menu-item-main";

  const icon = document.createElement("span");
  icon.className = `ui-icon ${options.iconClass}`;
  icon.setAttribute("aria-hidden", "true");

  const label = document.createElement("span");
  label.textContent = options.label;

  main.appendChild(icon);
  main.appendChild(label);
  btn.appendChild(main);

  if (options.shortcut || options.hasSubmenu) {
    const trailing = document.createElement("span");
    trailing.className = "topbar-menu-item-trailing";
    if (options.hasSubmenu) {
      const chevron = document.createElement("span");
      chevron.className = "ui-icon icon-topbar-chevron-right topbar-menu-item-chevron";
      chevron.setAttribute("aria-hidden", "true");
      trailing.appendChild(chevron);
    } else if (options.shortcut) {
      const kbd = document.createElement("span");
      kbd.className = "topbar-menu-item-shortcut";
      kbd.textContent = options.shortcut;
      trailing.appendChild(kbd);
    }
    btn.appendChild(trailing);
  }

  if (options.onClick && !options.disabled) {
    btn.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissTopbarMenus();
      options.onClick!();
    });
  }

  return btn;
}

function appendSeparator(menuEl: HTMLElement): void {
  const sep = document.createElement("div");
  sep.className = "topbar-menu-separator";
  sep.setAttribute("role", "separator");
  menuEl.appendChild(sep);
}

async function copySessionMarkdown(session: SessionSummary): Promise<void> {
  try {
    const bundle = await getSessionBundleIpc(session.id);
    await writeClipboardText(formatSessionAsMarkdown(bundle));
  } catch (err) {
    console.warn("[Topbar:Menu] Failed to copy session as Markdown:", err);
  }
}

async function openWorkspaceTarget(target: OpenInTarget, workspaceDir: string | null): Promise<void> {
  if (!workspaceDir) {
    return;
  }
  try {
    await openInAppIpc(target, workspaceDir);
  } catch (err) {
    console.warn(`[Topbar:Menu] Open in "${target}" failed:`, err);
  }
}

async function triggerRename(session: SessionSummary): Promise<void> {
  const nextTitle = await showPromptDialog({
    title: "Rename Conversation",
    message: "Enter a new title for this conversation:",
    defaultValue: session.title,
    placeholder: "Conversation title",
    confirmText: "Rename",
    icon: "pencil",
  });
  if (!nextTitle || !nextTitle.trim() || nextTitle.trim() === session.title) {
    return;
  }
  await renameSessionIpc(session.id, nextTitle.trim());
  await refreshSidebarContent();
}

async function triggerArchive(session: SessionSummary): Promise<void> {
  await archiveSessionIpc(session.id, true);
  if (appState.getActiveSessionId() === session.id) {
    appState.selectSession(null, null);
  }
  await refreshSidebarContent();
}

async function triggerDelete(session: SessionSummary): Promise<void> {
  const confirmed = await showConfirmDialog({
    title: "Delete Conversation",
    message: `Are you sure you want to delete "${session.title}"? This action cannot be undone.`,
    confirmText: "Delete",
    cancelText: "Cancel",
    isDanger: true,
    icon: "trash",
  });
  if (!confirmed) {
    return;
  }
  await deleteSessionIpc(session.id);
  if (appState.getActiveSessionId() === session.id) {
    appState.selectSession(null, null);
  }
  await refreshSidebarContent();
}

async function triggerMoveToProject(session: SessionSummary): Promise<void> {
  const workModel = buildSidebarRenderModel(sidebarState.getSessions(), "work", "");
  const options = [
    { value: "", label: "[Standalone Chat]" },
    ...workModel.projects.map((proj) => ({
      value: proj.workspace,
      label: proj.name,
      description: proj.workspace,
    })),
  ];

  const targetWorkspace = await showSelectDialog({
    title: "Move to project",
    message: `Choose destination for "${session.title}":`,
    options,
    initialValue: session.workspace_dir ?? "",
    confirmText: "Move",
    icon: "folder",
  });
  if (targetWorkspace === null) {
    return;
  }
  const normalized = targetWorkspace.trim() ? targetWorkspace.trim() : null;
  const updated = await moveSessionIpc(session.id, normalized);
  if (appState.getActiveSessionId() === session.id) {
    appState.selectSession(updated.id, updated.workspace_dir);
  }
  await refreshSidebarContent();
}

function openSubmenu(
  kind: TopbarSubmenuKind,
  triggerItem: HTMLButtonElement,
  session: SessionSummary,
  model: TopbarDisplayModel,
): void {
  if (!activeMenuEl) {
    return;
  }
  if (activeSubmenuKind === kind && activeSubmenuEl) {
    return;
  }

  dismissSubmenuOnly();
  activeSubmenuKind = kind;
  triggerItem.classList.add("is-submenu-open");

  const submenu = document.createElement("div");
  submenu.className = "topbar-submenu";
  submenu.setAttribute("role", "menu");

  if (kind === "copy") {
    submenu.appendChild(
      createMenuButton({
        label: "Copy deeplink",
        iconClass: "icon-topbar-copy",
        shortcut: "L",
        onClick: () => {
          void writeClipboardText(buildSessionDeeplink(session.id));
        },
      }),
    );
    submenu.appendChild(
      createMenuButton({
        label: "Copy as Markdown",
        iconClass: "icon-topbar-copy",
        shortcut: "M",
        onClick: () => {
          void copySessionMarkdown(session);
        },
      }),
    );
    if (model.hostKind !== "mobile") {
      submenu.appendChild(
        createMenuButton({
          label: "Copy working directory",
          iconClass: "icon-topbar-copy",
          shortcut: "D",
          disabled: !model.canCopyWorkingDir,
          onClick: () => {
            if (session.workspace_dir) {
              void writeClipboardText(session.workspace_dir);
            }
          },
        }),
      );
    }
  } else {
    submenu.appendChild(
      createMenuButton({
        label: "New window",
        iconClass: "icon-topbar-new-window",
        shortcut: "W",
        onClick: () => {
          void openNewWindowIpc().catch((err) => {
            console.warn("[Topbar:Menu] New window failed:", err);
          });
        },
      }),
    );
    for (const app of OPEN_IN_APPS) {
      submenu.appendChild(
        createMenuButton({
          label: app.label,
          iconClass: app.iconClass,
          disabled: !model.canOpenWorkspaceTargets,
          onClick: () => {
            void openWorkspaceTarget(app.target, session.workspace_dir);
          },
        }),
      );
    }
  }

  submenu.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(submenu);
  activeSubmenuEl = submenu;

  // Position using measured submenu dimensions so narrow viewports clamp cleanly.
  const itemRect = triggerItem.getBoundingClientRect();
  const parentMenuRect = activeMenuEl.getBoundingClientRect();
  const subRect = submenu.getBoundingClientRect();
  const coords = computeSubmenuCoordinates(
    itemRect,
    parentMenuRect,
    subRect.width || 196,
    subRect.height || 140,
    window.innerWidth,
    window.innerHeight,
  );
  submenu.style.left = `${coords.left}px`;
  submenu.style.top = `${coords.top}px`;
}

/** Opens (or toggles closed) the Liquid Glass `•••` dropdown anchored to `anchorBtn`. */
export function toggleTopbarMoreMenu(
  anchorBtn: HTMLElement,
  model: TopbarDisplayModel,
): void {
  const session = model.activeSession;
  if (!session) {
    dismissTopbarMenus();
    return;
  }

  if (activeMenuEl && activeAnchorBtn === anchorBtn) {
    dismissTopbarMenus();
    return;
  }

  dismissTopbarMenus();

  const menu = document.createElement("div");
  menu.id = "topbar-more-menu";
  menu.className = "topbar-more-menu";
  menu.setAttribute("role", "menu");

  // 1. Surface-specific overflow actions (items omitted from non-desktop topbars)
  const hasOverflow =
    model.overflowShareInMore ||
    model.overflowSummaryInMore ||
    model.overflowRightSidebarInMore ||
    model.overflowSettingsInMore;

  if (model.overflowShareInMore) {
    menu.appendChild(
      createMenuButton({
        label: "Share",
        iconClass: "icon-topbar-share",
        onClick: () => {
          void writeClipboardText(buildSessionDeeplink(session.id));
        },
      }),
    );
  }

  if (model.overflowSummaryInMore) {
    menu.appendChild(
      createMenuButton({
        label: model.summaryActive ? "Hide Summary" : "Summary",
        iconClass: "icon-topbar-summary",
        isChecked: model.summaryActive,
        onClick: () => {
          appState.toggleOverview();
        },
      }),
    );
  }

  if (model.overflowRightSidebarInMore) {
    menu.appendChild(
      createMenuButton({
        label: model.rightSidebarActive ? "Hide Right Sidebar" : "Right Sidebar",
        iconClass: "icon-topbar-right-sidebar",
        isChecked: model.rightSidebarActive,
        onClick: () => {
          appState.toggleRightSidebar();
        },
      }),
    );
  }

  if (model.overflowSettingsInMore) {
    menu.appendChild(
      createMenuButton({
        label: "Settings",
        iconClass: "icon-topbar-settings",
        onClick: () => {
          appState.setSettingsOpen(true);
        },
      }),
    );
  }

  if (hasOverflow) {
    appendSeparator(menu);
  }

  // 2. Canonical `•••` actions matching the reference dropdown
  const renameBtn = createMenuButton({
    label: "Rename",
    iconClass: "icon-topbar-pencil",
    onClick: () => {
      void triggerRename(session);
    },
  });
  renameBtn.addEventListener("mouseenter", dismissSubmenuOnly);
  menu.appendChild(renameBtn);

  const pinBtn = createMenuButton({
    label: session.pinned ? "Unpin chat" : "Pin chat",
    iconClass: "icon-topbar-pin",
    onClick: () => {
      void pinSessionIpc(session.id, !session.pinned).then(() => refreshSidebarContent());
    },
  });
  pinBtn.addEventListener("mouseenter", dismissSubmenuOnly);
  menu.appendChild(pinBtn);

  const forkBtn = createMenuButton({
    label: "Fork chat",
    iconClass: "icon-topbar-fork",
    onClick: () => {
      void forkSessionIpc(session.id).then(async (forked) => {
        appState.selectSession(forked.id, forked.workspace_dir);
        await refreshSidebarContent();
      });
    },
  });
  forkBtn.addEventListener("mouseenter", dismissSubmenuOnly);
  menu.appendChild(forkBtn);

  const copyTrigger = createMenuButton({
    label: "Copy",
    iconClass: "icon-topbar-copy",
    hasSubmenu: true,
  });
  copyTrigger.addEventListener("mouseenter", () => {
    openSubmenu("copy", copyTrigger, session, model);
  });
  copyTrigger.addEventListener("click", (event) => {
    event.stopPropagation();
    openSubmenu("copy", copyTrigger, session, model);
  });
  menu.appendChild(copyTrigger);

  if (model.canOpenIn) {
    const openInTrigger = createMenuButton({
      label: "Open in",
      iconClass: "icon-topbar-open-in",
      hasSubmenu: true,
    });
    openInTrigger.addEventListener("mouseenter", () => {
      openSubmenu("open_in", openInTrigger, session, model);
    });
    openInTrigger.addEventListener("click", (event) => {
      event.stopPropagation();
      openSubmenu("open_in", openInTrigger, session, model);
    });
    menu.appendChild(openInTrigger);
  }

  const archiveBtn = createMenuButton({
    label: "Archive",
    iconClass: "icon-topbar-archive",
    shortcut: "A",
    onClick: () => {
      void triggerArchive(session);
    },
  });
  archiveBtn.addEventListener("mouseenter", dismissSubmenuOnly);
  menu.appendChild(archiveBtn);

  const deleteBtn = createMenuButton({
    label: "Delete",
    iconClass: "icon-topbar-trash",
    isDanger: true,
    onClick: () => {
      void triggerDelete(session);
    },
  });
  deleteBtn.addEventListener("mouseenter", dismissSubmenuOnly);
  menu.appendChild(deleteBtn);

  if (model.canMoveToProject) {
    const moveBtn = createMenuButton({
      label: "Move to project",
      iconClass: "icon-topbar-move",
      onClick: () => {
        void triggerMoveToProject(session);
      },
    });
    moveBtn.addEventListener("mouseenter", dismissSubmenuOnly);
    menu.appendChild(moveBtn);
  }

  menu.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(menu);
  activeMenuEl = menu;
  activeAnchorBtn = anchorBtn;
  activeMenuContext = { session, model };
  anchorBtn.classList.add("active");
  anchorBtn.setAttribute("aria-expanded", "true");

  const anchorRect = anchorBtn.getBoundingClientRect();
  const menuRect = menu.getBoundingClientRect();
  const coords = computeDropdownCoordinates(
    anchorRect,
    menuRect.width || 200,
    menuRect.height || 280,
    window.innerWidth,
    window.innerHeight,
  );
  menu.style.left = `${coords.left}px`;
  menu.style.top = `${coords.top}px`;
}

/** Handles keyboard shortcuts (`L`, `M`, `D`, `W`, `A`, `Escape`) while the `•••` menu is open. */
export function handleTopbarMenuKeydown(event: KeyboardEvent): boolean {
  if (!activeMenuEl || !activeMenuContext) {
    return false;
  }

  if (event.key === "Escape") {
    event.preventDefault();
    dismissTopbarMenus();
    return true;
  }

  if (event.ctrlKey || event.metaKey || event.altKey) {
    return false;
  }

  const { session, model } = activeMenuContext;
  const key = event.key.toLowerCase();

  if (key === "l") {
    event.preventDefault();
    dismissTopbarMenus();
    void writeClipboardText(buildSessionDeeplink(session.id));
    return true;
  }
  if (key === "m") {
    event.preventDefault();
    dismissTopbarMenus();
    void copySessionMarkdown(session);
    return true;
  }
  if (key === "d" && model.canCopyWorkingDir && session.workspace_dir) {
    event.preventDefault();
    dismissTopbarMenus();
    void writeClipboardText(session.workspace_dir);
    return true;
  }
  if (key === "w" && model.canOpenIn) {
    event.preventDefault();
    dismissTopbarMenus();
    void openNewWindowIpc().catch((err) => {
      console.warn("[Topbar:Menu] New window failed:", err);
    });
    return true;
  }
  if (key === "a") {
    event.preventDefault();
    dismissTopbarMenus();
    void triggerArchive(session);
    return true;
  }

  return false;
}
