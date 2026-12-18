/**
 * Liquid Glass Popover Menus for the Main Content Input Panel
 * (`apps/ui/src/ts/main-content/input/menu.ts`).
 *
 * Implements viewport-clamped popovers for Project selection, Git Branch checkout,
 * Attach (`+`) actions, and Model + Reasoning Effort switching using strictly
 * `document.createElement` + `textContent` (zero `innerHTML`).
 */

import { buildSidebarRenderModel, sidebarState } from "../../left-sidebar/state.js";
import { pickDirectoryWithFallback } from "../../shared/directoryPicker.js";
import { appState } from "../../shared/state.js";
import type { ProviderInfo, ReasoningEffort } from "../../shared/types.js";
import { listWorkspaceEntriesIpc } from "./ipc.js";
import {
  computeInputPopoverCoordinates,
  getMentionCategoriesForMode,
  getSlashCommandsForMode,
  resolveProviderIconClass,
} from "./state.js";
import type {
  InputDisplayModel,
  InputPopoverKind,
  InputTriggerMatch,
  McpSlashServer,
  MentionCategoryDescriptor,
} from "./types.js";

export interface InputPopoverCallbacks {
  onSelectWorkspace: (workspaceDir: string) => void;
  onSelectBranch: (branchName: string) => void;
  onTriggerFilePicker: () => void;
  onInsertPrefix: (prefix: "@" | "/") => void;
  onApplyTriggerCompletion: (match: InputTriggerMatch, insertion: string) => void;
  onSelectModel: (
    providerId: string,
    modelId: string,
    modelLabel: string,
    contextWindowLimit: number,
  ) => void;
  onSelectReasoning: (effort: ReasoningEffort) => void;
}

const REASONING_OPTIONS: ReadonlyArray<{ effort: ReasoningEffort; label: string }> = [
  { effort: "off", label: "Off" },
  { effort: "low", label: "Low" },
  { effort: "medium", label: "Medium" },
  { effort: "high", label: "High" },
];

let activePopoverEl: HTMLElement | null = null;
let activeAnchorEl: HTMLElement | null = null;
let activePopoverKind: InputPopoverKind | null = null;
let activeTriggerItems: HTMLButtonElement[] = [];
let activeTriggerIndex = 0;

/** Returns whether any input panel popover is currently open. */
export function isInputPopoverOpen(): boolean {
  return activePopoverEl !== null;
}

/** Returns whether a `/` or `@` trigger drop-up is currently open. */
export function isTriggerPopoverOpen(): boolean {
  return activePopoverKind === "slash" || activePopoverKind === "mention";
}

/** Closes any open input popover and resets its anchor ARIA/active state. */
export function dismissInputPopovers(): void {
  if (activePopoverEl) {
    activePopoverEl.remove();
    activePopoverEl = null;
  }
  if (activeAnchorEl) {
    activeAnchorEl.classList.remove("active");
    activeAnchorEl.setAttribute("aria-expanded", "false");
    activeAnchorEl = null;
  }
  activePopoverKind = null;
  activeTriggerItems = [];
  activeTriggerIndex = 0;
}

function setActiveTriggerIndex(nextIndex: number): void {
  if (activeTriggerItems.length === 0) {
    activeTriggerIndex = 0;
    return;
  }
  const len = activeTriggerItems.length;
  activeTriggerIndex = ((nextIndex % len) + len) % len;
  activeTriggerItems.forEach((btn, idx) => {
    const selected = idx === activeTriggerIndex;
    btn.classList.toggle("is-highlighted", selected);
    btn.setAttribute("aria-selected", String(selected));
    if (selected && typeof btn.scrollIntoView === "function") {
      btn.scrollIntoView({ block: "nearest" });
    }
  });
}

/**
 * Handles keyboard navigation (`ArrowUp`, `ArrowDown`, `Enter`, `Tab`) while a
 * `/` or `@` trigger drop-up is open. Returns `true` if the event was handled.
 */
export function handleTriggerPopoverKeydown(event: KeyboardEvent): boolean {
  if (!isTriggerPopoverOpen() || activeTriggerItems.length === 0) {
    return false;
  }
  if (event.key === "ArrowDown") {
    event.preventDefault();
    setActiveTriggerIndex(activeTriggerIndex + 1);
    return true;
  }
  if (event.key === "ArrowUp") {
    event.preventDefault();
    setActiveTriggerIndex(activeTriggerIndex - 1);
    return true;
  }
  if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    activeTriggerItems[activeTriggerIndex]?.click();
    return true;
  }
  return false;
}

/** Handles global `Escape` dismissal when an input popover is open. */
export function handleInputPopoverKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape" && activePopoverEl) {
    event.preventDefault();
    event.stopPropagation();
    const anchor = activeAnchorEl;
    dismissInputPopovers();
    anchor?.focus();
  }
}

function positionPopover(
  popover: HTMLElement,
  anchor: HTMLElement,
  align: "start" | "end",
  preferAbove: boolean,
): void {
  document.body.appendChild(popover);
  const anchorRect = anchor.getBoundingClientRect();
  const popoverRect = popover.getBoundingClientRect();
  const coords = computeInputPopoverCoordinates(
    anchorRect,
    { width: popoverRect.width || 220, height: popoverRect.height || 160 },
    { width: window.innerWidth, height: window.innerHeight },
    align,
    preferAbove,
  );
  popover.dataset.placement = coords.placement;
  popover.style.left = `${coords.left}px`;
  popover.style.top = `${coords.top}px`;
}

function createCheckableRow(
  labelText: string,
  isChecked: boolean,
  iconClass: string | null,
  onClick: () => void,
  subtitleText?: string,
  isBrandIcon: boolean = false,
): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "input-popover-item";
  btn.setAttribute("role", "menuitemradio");
  btn.setAttribute("aria-checked", String(isChecked));
  if (isChecked) {
    btn.classList.add("is-checked");
  }

  const main = document.createElement("span");
  main.className = "input-popover-item-main";

  if (iconClass) {
    const icon = document.createElement("span");
    icon.className = isBrandIcon ? `input-provider-icon ${iconClass}` : `ui-icon ${iconClass}`;
    icon.setAttribute("aria-hidden", "true");
    main.appendChild(icon);
  }

  const textGroup = document.createElement("span");
  textGroup.className = "input-popover-item-text";

  const label = document.createElement("span");
  label.className = "input-popover-item-label";
  label.textContent = labelText;
  textGroup.appendChild(label);

  if (subtitleText) {
    const sub = document.createElement("span");
    sub.className = "input-popover-item-sub";
    sub.textContent = subtitleText;
    textGroup.appendChild(sub);
  }

  main.appendChild(textGroup);
  btn.appendChild(main);

  const check = document.createElement("span");
  check.className = "ui-icon icon-input-check input-popover-check";
  check.setAttribute("aria-hidden", "true");
  btn.appendChild(check);

  btn.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissInputPopovers();
    onClick();
  });

  return btn;
}

function createActionRow(
  labelText: string,
  iconClass: string,
  onClick: () => void,
  trailingText?: string,
): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "input-popover-item";
  btn.setAttribute("role", "menuitem");

  const main = document.createElement("span");
  main.className = "input-popover-item-main";

  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  main.appendChild(icon);

  const label = document.createElement("span");
  label.className = "input-popover-item-label";
  label.textContent = labelText;
  main.appendChild(label);

  btn.appendChild(main);

  if (trailingText) {
    const trailing = document.createElement("span");
    trailing.className = "input-popover-shortcut";
    trailing.textContent = trailingText;
    btn.appendChild(trailing);
  }

  btn.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissInputPopovers();
    onClick();
  });

  return btn;
}

function buildProjectPopover(
  model: InputDisplayModel,
  callbacks: InputPopoverCallbacks,
): HTMLElement {
  const menu = document.createElement("div");
  menu.className = "input-popover input-popover--project";
  menu.setAttribute("role", "menu");
  menu.setAttribute("aria-label", "Select project workspace");

  const workModel = buildSidebarRenderModel(sidebarState.getSessions(), "work", "");
  const projects = [...workModel.projects];

  // Ensure the active draft workspace still appears even if it has zero saved sessions yet.
  if (
    model.resolvedWorkspaceDir &&
    !projects.some((proj) => proj.workspace === model.resolvedWorkspaceDir)
  ) {
    projects.unshift({
      workspace: model.resolvedWorkspaceDir,
      name: model.projectName,
      sessions: [],
    });
  }

  for (const project of projects) {
    const isActive = project.workspace === model.resolvedWorkspaceDir;
    menu.appendChild(
      createCheckableRow(
        project.name,
        isActive,
        "icon-input-folder",
        () => callbacks.onSelectWorkspace(project.workspace),
        project.workspace,
      ),
    );
  }

  if (projects.length > 0) {
    const sep = document.createElement("div");
    sep.className = "input-popover-separator";
    sep.setAttribute("role", "separator");
    menu.appendChild(sep);
  }

  menu.appendChild(
    createActionRow("Open Project Folder...", "icon-input-folder", () => {
      void pickDirectoryWithFallback({
        title: "Select Project Workspace",
        defaultPath: model.resolvedWorkspaceDir ?? "",
      }).then((selected) => {
        if (selected && selected.trim()) {
          callbacks.onSelectWorkspace(selected.trim());
        }
      });
    }),
  );

  menu.addEventListener("click", (event) => event.stopPropagation());
  return menu;
}

function buildBranchPopover(
  model: InputDisplayModel,
  branches: string[],
  callbacks: InputPopoverCallbacks,
): HTMLElement {
  const menu = document.createElement("div");
  menu.className = "input-popover input-popover--branch";
  menu.setAttribute("role", "menu");
  menu.setAttribute("aria-label", "Select Git branch");

  if (!model.hasGitRepo || branches.length === 0) {
    const empty = document.createElement("div");
    empty.className = "input-popover-empty";
    empty.textContent = "No Git repository found in this folder.";
    menu.appendChild(empty);
    menu.addEventListener("click", (event) => event.stopPropagation());
    return menu;
  }

  const allBranches = branches.includes(model.branchName)
    ? branches
    : [model.branchName, ...branches];

  for (const branch of allBranches) {
    const isActive = branch === model.branchName;
    menu.appendChild(
      createCheckableRow(branch, isActive, "icon-input-branch", () => {
        callbacks.onSelectBranch(branch);
      }),
    );
  }

  menu.addEventListener("click", (event) => event.stopPropagation());
  return menu;
}

function buildAttachPopover(
  model: InputDisplayModel,
  callbacks: InputPopoverCallbacks,
): HTMLElement {
  const menu = document.createElement("div");
  menu.className = "input-popover input-popover--attach";
  menu.setAttribute("role", "menu");
  menu.setAttribute("aria-label", "Add context or attachments");

  menu.appendChild(
    createActionRow("Upload Image or File", "icon-input-image", () => {
      callbacks.onTriggerFilePicker();
    }),
  );
  menu.appendChild(
    createActionRow(
      model.activeMode === "research" ? "Mention" : "Mention File",
      "icon-input-at",
      () => {
        callbacks.onInsertPrefix("@");
      },
      "@",
    ),
  );
  menu.appendChild(
    createActionRow(
      "Slash Command",
      "icon-input-file",
      () => {
        callbacks.onInsertPrefix("/");
      },
      "/",
    ),
  );

  menu.addEventListener("click", (event) => event.stopPropagation());
  return menu;
}

function createTriggerRow(
  titleText: string,
  subtitleText: string | undefined,
  iconClass: string,
  onClick: () => void,
  keepOpenOnClick: boolean = false,
): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "input-popover-item input-trigger-item";
  btn.setAttribute("role", "option");
  btn.setAttribute("aria-selected", "false");

  const main = document.createElement("span");
  main.className = "input-popover-item-main input-trigger-main";

  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  main.appendChild(icon);

  const label = document.createElement("span");
  label.className = "input-trigger-label";
  label.textContent = titleText;
  main.appendChild(label);

  if (subtitleText) {
    const desc = document.createElement("span");
    desc.className = "input-trigger-desc";
    desc.textContent = subtitleText;
    main.appendChild(desc);
  }

  btn.appendChild(main);
  btn.addEventListener("click", (event) => {
    event.stopPropagation();
    if (!keepOpenOnClick) {
      dismissInputPopovers();
    }
    onClick();
  });

  return btn;
}

function buildSlashPopover(
  model: InputDisplayModel,
  match: InputTriggerMatch,
  callbacks: InputPopoverCallbacks,
  mcpServers: readonly McpSlashServer[],
): { menu: HTMLElement; items: HTMLButtonElement[] } {
  const menu = document.createElement("div");
  menu.className = "input-popover input-popover--slash";
  menu.setAttribute("role", "listbox");
  menu.setAttribute("aria-label", "Slash commands");

  const commands = getSlashCommandsForMode(model.activeMode, match.query);
  const items: HTMLButtonElement[] = [];

  for (const cmd of commands) {
    const row = createTriggerRow(
      cmd.label,
      cmd.description,
      cmd.iconClass,
      () => {
        callbacks.onApplyTriggerCompletion(match, `${cmd.command} `);
      },
    );
    items.push(row);
    menu.appendChild(row);
  }

  const query = match.query.toLowerCase();
  for (const server of mcpServers) {
    if (!server.server_id.toLowerCase().includes(query)) continue;
    const row = createTriggerRow(server.server_id, server.description ?? "", "icon-sidebar-connectors", () => {
      callbacks.onApplyTriggerCompletion(match, `/mcp:${encodeURIComponent(server.server_id)} `);
    });
    items.push(row);
    menu.appendChild(row);
  }

  if (items.length === 0) {
    const empty = document.createElement("div");
    empty.className = "input-popover-empty";
    empty.textContent = "No matching slash commands";
    menu.appendChild(empty);
  }

  menu.addEventListener("click", (event) => event.stopPropagation());
  return { menu, items };
}

function renderMentionDrilldown(
  menu: HTMLElement,
  category: MentionCategoryDescriptor,
  model: InputDisplayModel,
  match: InputTriggerMatch,
  callbacks: InputPopoverCallbacks,
): void {
  menu.textContent = "";
  activeTriggerItems = [];

  const header = document.createElement("div");
  header.className = "input-mention-drilldown-header";

  const backBtn = document.createElement("button");
  backBtn.type = "button";
  backBtn.className = "input-mention-back-btn";
  backBtn.textContent = `← ${category.label}`;
  backBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    const rebuilt = buildMentionPopover(model, match, callbacks);
    menu.textContent = "";
    while (rebuilt.menu.firstChild) {
      menu.appendChild(rebuilt.menu.firstChild);
    }
    activeTriggerItems = rebuilt.items;
    setActiveTriggerIndex(0);
  });
  header.appendChild(backBtn);

  const searchInput = document.createElement("input");
  searchInput.type = "text";
  searchInput.className = "input-mention-search";
  searchInput.placeholder = `Filter ${category.label.toLowerCase()}...`;
  header.appendChild(searchInput);
  menu.appendChild(header);

  const listWrap = document.createElement("div");
  listWrap.className = "input-mention-list";
  menu.appendChild(listWrap);

  const renderResults = (items: Array<{ label: string; sub?: string; insert: string; icon: string }>) => {
    listWrap.textContent = "";
    activeTriggerItems = [];
    for (const entry of items) {
      const row = createTriggerRow(entry.label, entry.sub, entry.icon, () => {
        callbacks.onApplyTriggerCompletion(match, `${entry.insert} `);
      });
      activeTriggerItems.push(row);
      listWrap.appendChild(row);
    }
    if (items.length === 0) {
      const empty = document.createElement("div");
      empty.className = "input-popover-empty";
      empty.textContent = `No ${category.label.toLowerCase()} found`;
      listWrap.appendChild(empty);
    }
    setActiveTriggerIndex(0);
  };

  if (category.id === "conversation") {
    const loadConversations = (q: string) => {
      const needle = q.trim().toLowerCase();
      const sessions = sidebarState
        .getSessions()
        .filter((s) => !needle || s.title.toLowerCase().includes(needle))
        .slice(0, 50);
      renderResults(
        sessions.map((s) => ({
          label: s.title,
          sub: s.mode === "work" ? (s.workspace_dir ?? "Work") : "Research",
          insert: `@${s.title}`,
          icon: "icon-input-chats",
        })),
      );
    };
    loadConversations("");
    searchInput.addEventListener("input", () => loadConversations(searchInput.value));
    searchInput.focus();
    return;
  }

  const kind = category.id === "directories" ? "directories" : category.id === "rules" ? "rules" : "files";
  const icon =
    kind === "directories"
      ? "icon-input-folder"
      : kind === "rules"
        ? "icon-input-rules"
        : "icon-input-file";

  const loading = document.createElement("div");
  loading.className = "input-popover-empty";
  loading.textContent = `Loading ${category.label.toLowerCase()}...`;
  listWrap.appendChild(loading);

  const fetchEntries = (q: string) => {
    void listWorkspaceEntriesIpc(model.resolvedWorkspaceDir, kind, q, 60)
      .then((entries) => {
        renderResults(
          entries.map((entry) => ({
            label: entry.path,
            insert: `@${entry.path}`,
            icon,
          })),
        );
      })
      .catch(() => {
        renderResults([]);
      });
  };
  fetchEntries("");
  searchInput.addEventListener("input", () => fetchEntries(searchInput.value));
  searchInput.focus();
}

function buildMentionPopover(
  model: InputDisplayModel,
  match: InputTriggerMatch,
  callbacks: InputPopoverCallbacks,
): { menu: HTMLElement; items: HTMLButtonElement[] } {
  const menu = document.createElement("div");
  menu.className = "input-popover input-popover--mention";
  menu.setAttribute("role", "listbox");
  menu.setAttribute("aria-label", "Mention context");

  const googleSignedIn = appState.getSnapshot().authAccount !== null;
  const hasWorkspace = Boolean(model.resolvedWorkspaceDir && model.resolvedWorkspaceDir.trim());
  const categories = getMentionCategoriesForMode(
    model.activeMode,
    googleSignedIn,
    hasWorkspace,
    match.query,
  );
  const items: HTMLButtonElement[] = [];

  for (const cat of categories) {
    const keepOpen =
      cat.id === "files" ||
      cat.id === "directories" ||
      cat.id === "rules" ||
      cat.id === "conversation";
    const row = createTriggerRow(
      cat.label,
      cat.subtitle,
      cat.iconClass,
      () => {
        if (cat.id === "google_drive" && !googleSignedIn) {
          appState.openSettings("connectors");
          return;
        }
        if (cat.directToken) {
          callbacks.onApplyTriggerCompletion(match, `${cat.directToken} `);
          return;
        }
        renderMentionDrilldown(menu, cat, model, match, callbacks);
      },
      keepOpen,
    );
    items.push(row);
    menu.appendChild(row);
  }

  if (items.length === 0) {
    const empty = document.createElement("div");
    empty.className = "input-popover-empty";
    empty.textContent = "No matching mention sources";
    menu.appendChild(empty);
  }

  menu.addEventListener("click", (event) => event.stopPropagation());
  return { menu, items };
}

/**
 * Opens or updates the `/` slash command or `@` mention drop-up anchored to `anchor`.
 */
export function showTriggerPopover(
  kind: "slash" | "mention",
  anchor: HTMLElement,
  model: InputDisplayModel,
  match: InputTriggerMatch,
  callbacks: InputPopoverCallbacks,
  mcpServers: readonly McpSlashServer[] = [],
): void {
  dismissInputPopovers();

  const built =
    kind === "slash"
      ? buildSlashPopover(model, match, callbacks, mcpServers)
      : buildMentionPopover(model, match, callbacks);

  activePopoverEl = built.menu;
  activeAnchorEl = anchor;
  activePopoverKind = kind;
  activeTriggerItems = built.items;
  setActiveTriggerIndex(0);

  // Match the input pill width when anchored to `#input-pill` for a clean full-width drop-up.
  const anchorRect = anchor.getBoundingClientRect();
  if (anchorRect.width > 240) {
    built.menu.style.width = `${Math.round(anchorRect.width)}px`;
  }

  positionPopover(built.menu, anchor, "start", true);
}

function buildModelPopover(
  model: InputDisplayModel,
  providers: ProviderInfo[],
  callbacks: InputPopoverCallbacks,
): HTMLElement {
  const menu = document.createElement("div");
  menu.className = "input-popover input-popover--model";
  menu.setAttribute("role", "menu");
  menu.setAttribute("aria-label", "Select model and reasoning effort");

  // Reasoning effort segmented bar
  const reasoningHeader = document.createElement("div");
  reasoningHeader.className = "input-popover-reasoning-section";

  const reasoningLabelRow = document.createElement("div");
  reasoningLabelRow.className = "input-popover-section-title";

  const reasoningIcon = document.createElement("span");
  reasoningIcon.className = "ui-icon icon-input-reasoning";
  reasoningIcon.setAttribute("aria-hidden", "true");
  reasoningLabelRow.appendChild(reasoningIcon);

  const reasoningTitle = document.createElement("span");
  reasoningTitle.textContent = "Reasoning Effort";
  reasoningLabelRow.appendChild(reasoningTitle);

  const segmented = document.createElement("div");
  segmented.className = "input-reasoning-segmented";
  segmented.setAttribute("role", "radiogroup");
  segmented.setAttribute("aria-label", "Reasoning Effort");

  for (const option of REASONING_OPTIONS) {
    const pill = document.createElement("button");
    pill.type = "button";
    pill.className = "input-reasoning-pill";
    const active = option.effort === model.reasoningEffort;
    if (active) {
      pill.classList.add("is-active");
    }
    pill.setAttribute("role", "radio");
    pill.setAttribute("aria-checked", String(active));
    pill.textContent = option.label;
    pill.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissInputPopovers();
      callbacks.onSelectReasoning(option.effort);
    });
    segmented.appendChild(pill);
  }

  reasoningHeader.appendChild(reasoningLabelRow);
  reasoningHeader.appendChild(segmented);
  menu.appendChild(reasoningHeader);

  const sep = document.createElement("div");
  sep.className = "input-popover-separator";
  sep.setAttribute("role", "separator");
  menu.appendChild(sep);

  const listWrap = document.createElement("div");
  listWrap.className = "input-popover-model-list";

  let renderedCount = 0;
  for (const provider of providers) {
    if (!provider.configured || provider.models.length === 0) {
      continue;
    }

    const groupHeader = document.createElement("div");
    groupHeader.className = "input-popover-group-label";
    groupHeader.textContent = provider.label;
    listWrap.appendChild(groupHeader);

    for (const entry of provider.models) {
      renderedCount += 1;
      const isSelected = entry.id === model.modelId && provider.id === model.providerId;
      const row = createCheckableRow(
        entry.label,
        isSelected,
        resolveProviderIconClass(provider.id),
        () => callbacks.onSelectModel(provider.id, entry.id, entry.label, entry.context_window),
        undefined,
        true,
      );
      listWrap.appendChild(row);
    }
  }

  if (renderedCount === 0) {
    const emptyState = document.createElement("div");
    emptyState.className = "input-popover-empty";
    emptyState.textContent = "No models available. Configure a provider in Settings.";
    listWrap.appendChild(emptyState);
  }

  menu.appendChild(listWrap);
  menu.addEventListener("click", (event) => event.stopPropagation());
  return menu;
}

/**
 * Toggles one of the four Liquid Glass input popovers anchored to `anchor`.
 * Clicking the same active trigger closes it cleanly.
 */
export function toggleInputPopover(
  kind: InputPopoverKind,
  anchor: HTMLElement,
  model: InputDisplayModel,
  availableBranches: string[],
  providers: ProviderInfo[],
  callbacks: InputPopoverCallbacks,
): void {
  const isSameTrigger = activePopoverKind === kind && activeAnchorEl === anchor;
  dismissInputPopovers();
  if (isSameTrigger) {
    return;
  }

  let popover: HTMLElement;
  let align: "start" | "end" = "start";
  const preferAbove = true;

  switch (kind) {
    case "project":
      popover = buildProjectPopover(model, callbacks);
      break;
    case "branch":
      popover = buildBranchPopover(model, availableBranches, callbacks);
      break;
    case "attach":
      popover = buildAttachPopover(model, callbacks);
      break;
    case "model":
      popover = buildModelPopover(model, providers, callbacks);
      align = "end";
      break;
    default:
      return;
  }

  activePopoverEl = popover;
  activeAnchorEl = anchor;
  activePopoverKind = kind;
  anchor.classList.add("active");
  anchor.setAttribute("aria-expanded", "true");

  positionPopover(popover, anchor, align, preferAbove);
}
