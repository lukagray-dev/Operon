/**
 * Liquid Glass Popover Menus for the Main Content Input Panel
 * (`apps/ui/src/ts/main-content/input/menu.ts`).
 *
 * Implements viewport-clamped popovers for Project selection, Git Branch checkout,
 * Attach (`+`) actions, and Model + Reasoning Effort switching using strictly
 * `document.createElement` + `textContent` (zero `innerHTML`).
 */

import { buildSidebarRenderModel, sidebarState } from "../../left-sidebar/state.js";
import { showPromptDialog } from "../../shared/dialog.js";
import type { ProviderInfo, ReasoningEffort } from "../../shared/types.js";
import { computeInputPopoverCoordinates, resolveProviderIconClass } from "./state.js";
import type { InputDisplayModel, InputPopoverKind } from "./types.js";

export interface InputPopoverCallbacks {
  onSelectWorkspace: (workspaceDir: string) => void;
  onSelectBranch: (branchName: string) => void;
  onTriggerFilePicker: () => void;
  onInsertPrefix: (prefix: "@" | "/") => void;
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

/** Returns whether any input panel popover is currently open. */
export function isInputPopoverOpen(): boolean {
  return activePopoverEl !== null;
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
      void showPromptDialog({
        title: "Select Project Workspace",
        message: "Enter a local project folder path for this Work conversation:",
        defaultValue: model.resolvedWorkspaceDir ?? "",
        placeholder: "D:\\Projects\\my-app",
        confirmText: "Use Folder",
        icon: "folder",
      }).then((entered) => {
        if (entered && entered.trim()) {
          callbacks.onSelectWorkspace(entered.trim());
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

function buildAttachPopover(callbacks: InputPopoverCallbacks): HTMLElement {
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
      "Mention File",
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
    if (provider.models.length === 0) {
      continue;
    }

    const groupHeader = document.createElement("div");
    groupHeader.className = "input-popover-group-label";
    groupHeader.textContent = provider.configured
      ? provider.label
      : `${provider.label} (Not configured)`;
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
      if (!provider.configured) {
        row.disabled = true;
      }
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
      popover = buildAttachPopover(callbacks);
      break;
    case "model":
      popover = buildModelPopover(model, providers, callbacks);
      align = "end";
      break;
  }

  activePopoverEl = popover;
  activeAnchorEl = anchor;
  activePopoverKind = kind;
  anchor.classList.add("active");
  anchor.setAttribute("aria-expanded", "true");

  positionPopover(popover, anchor, align, preferAbove);
}
