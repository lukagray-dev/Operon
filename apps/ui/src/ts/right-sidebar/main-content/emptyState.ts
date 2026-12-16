/**
 * Right Sidebar Empty State Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/emptyState.ts`).
 *
 * Matches Screenshot 2 & 4 (without Background Tasks):
 * 1. Top `Search or enter a URL` omnibox + `⋮` menu (lives inside Empty State, not Tabbar)
 * 2. Quick Actions (`Review`, `Open File`, `Terminal`, `Browser`, `Side Question`)
 * 3. `Artifacts` section with live count badge
 * 4. `Modified Files` section with dev-tools file icons, basename, and directory path
 */

import { openBrowser } from "./browser/browser.js";
import { openSavedSideChat } from "./side-question/actions.js";
import { getSideChats } from "./side-question/archive.js";
import { resolveDevToolFileIcon } from "../../main-content/messages/asistant/work-group/tool-file-meta.js";
import { appState } from "../../shared/state.js";
import { mapTargetToTabKind, rightSidebarState } from "../state.js";
import type { RightSidebarDisplayModel } from "../types.js";

let emptyOverflowMenuEl: HTMLElement | null = null;

/** Dismisses any open `⋮` menu inside the Right Sidebar Empty State. */
export function dismissRightSidebarEmptyMenu(): void {
  if (emptyOverflowMenuEl) {
    emptyOverflowMenuEl.remove();
    emptyOverflowMenuEl = null;
  }
  const btn = document.getElementById("btn-right-sidebar-empty-more");
  btn?.classList.remove("active");
  btn?.setAttribute("aria-expanded", "false");
}

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

function createSectionHeader(title: string, count: number): HTMLElement {
  const header = document.createElement("div");
  header.className = "right-sidebar-section-header";

  const label = document.createElement("span");
  label.className = "right-sidebar-section-title";
  label.textContent = title;

  const badge = document.createElement("span");
  badge.className = "right-sidebar-count-badge";
  badge.textContent = String(count);

  header.append(label, badge);
  return header;
}

function openEmptyOverflowMenu(anchorBtn: HTMLButtonElement): void {
  if (emptyOverflowMenuEl) {
    dismissRightSidebarEmptyMenu();
    return;
  }

  const menu = document.createElement("div");
  menu.className = "right-sidebar-more-menu";
  menu.setAttribute("role", "menu");

  if (rightSidebarState.getSearchQuery().trim().length > 0) {
    const clearItem = document.createElement("button");
    clearItem.type = "button";
    clearItem.className = "right-sidebar-more-item";
    clearItem.setAttribute("role", "menuitem");
    clearItem.appendChild(createIcon("icon-right-sidebar-close"));
    const label = document.createElement("span");
    label.textContent = "Clear Search";
    clearItem.appendChild(label);
    clearItem.addEventListener("click", (event) => {
      event.stopPropagation();
      dismissRightSidebarEmptyMenu();
      rightSidebarState.setSearchQuery("");
    });
    menu.appendChild(clearItem);
  }

  const closeItem = document.createElement("button");
  closeItem.type = "button";
  closeItem.className = "right-sidebar-more-item";
  closeItem.setAttribute("role", "menuitem");
  closeItem.appendChild(createIcon("icon-right-sidebar-close"));
  const closeLabel = document.createElement("span");
  closeLabel.textContent = "Close Right Sidebar";
  closeItem.appendChild(closeLabel);
  closeItem.addEventListener("click", (event) => {
    event.stopPropagation();
    dismissRightSidebarEmptyMenu();
    appState.setRightSidebarOpen(false);
  });
  menu.appendChild(closeItem);

  menu.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(menu);
  emptyOverflowMenuEl = menu;
  anchorBtn.classList.add("active");
  anchorBtn.setAttribute("aria-expanded", "true");

  const anchorRect = anchorBtn.getBoundingClientRect();
  const menuRect = menu.getBoundingClientRect();
  const margin = 8;
  const left = Math.max(
    margin,
    Math.min(
      window.innerWidth - (menuRect.width || 176) - margin,
      anchorRect.right - (menuRect.width || 176),
    ),
  );
  const top = Math.max(
    margin,
    Math.min(window.innerHeight - (menuRect.height || 80) - margin, anchorRect.bottom + 6),
  );
  menu.style.left = `${Math.round(left)}px`;
  menu.style.top = `${Math.round(top)}px`;
}

function buildDynamicSections(model: RightSidebarDisplayModel): DocumentFragment {
  const frag = document.createDocumentFragment();

  // 1. Primary 5 quick actions (`Review`, `Open File`, `Terminal`, `Browser`, `Side Question`)
  const actionsList = document.createElement("nav");
  actionsList.className = "right-sidebar-actions-list";
  actionsList.setAttribute("aria-label", "Workspace tools");

  for (const action of model.quickActions) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "right-sidebar-action-row";
    btn.dataset.rightSidebarAction = action.id;

    btn.appendChild(createIcon(action.iconClass));

    const label = document.createElement("span");
    label.className = "right-sidebar-action-label";
    label.textContent = action.label;
    btn.appendChild(label);

    btn.addEventListener("click", () => {
      if (action.id === "browser") openBrowser();
      else rightSidebarState.openTab({ kind: mapTargetToTabKind(action.id) });
    });

    actionsList.appendChild(btn);
  }
  frag.appendChild(actionsList);

  // 2. Artifacts section (Walkthrough, Implementation Plan, etc.)
  const artifactsSection = document.createElement("section");
  artifactsSection.className = "right-sidebar-section";
  artifactsSection.appendChild(createSectionHeader("Artifacts", model.totalArtifactCount));

  if (model.artifacts.length === 0) {
    const empty = document.createElement("div");
    empty.className = "right-sidebar-empty-hint";
    empty.textContent = model.searchQuery.trim()
      ? "No matching artifacts."
      : "No artifacts generated in this session yet.";
    artifactsSection.appendChild(empty);
  } else {
    const list = document.createElement("div");
    list.className = "right-sidebar-section-list";
    for (const artifact of model.artifacts) {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "right-sidebar-item-row";
      row.title = artifact.path;

      const iconClass =
        artifact.kind === "walkthrough"
          ? "icon-right-sidebar-walkthrough"
          : "icon-right-sidebar-plan";
      row.appendChild(createIcon(iconClass));

      const title = document.createElement("span");
      title.className = "right-sidebar-item-title";
      title.textContent = artifact.title;
      row.appendChild(title);

      row.addEventListener("click", () => {
        rightSidebarState.openTab({
          kind: "artifacts",
          title: artifact.title,
          filePath: artifact.path,
        });
      });
      list.appendChild(row);
    }
    artifactsSection.appendChild(list);
  }
  frag.appendChild(artifactsSection);

  const chats = getSideChats();
  const query = model.searchQuery.trim().toLowerCase();
  const visibleChats = chats.filter((chat) => chat.title.toLowerCase().includes(query));
  const sideChatSection = document.createElement("section");
  sideChatSection.className = "right-sidebar-section";
  sideChatSection.append(createSectionHeader("Side Chats", chats.length));
  const chatList = document.createElement("div");
  chatList.className = "right-sidebar-section-list";
  for (const chat of visibleChats) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "right-sidebar-item-row";
    row.dataset.sideChatId = chat.thread_id;
    row.title = chat.title;
    const label = document.createElement("span");
    label.className = "right-sidebar-item-title";
    label.textContent = chat.title;
    row.append(createIcon("icon-right-sidebar-side-question"), label);
    row.onclick = () => void openSavedSideChat(chat);
    chatList.append(row);
  }
  if (!visibleChats.length) {
    const empty = document.createElement("div");
    empty.className = "right-sidebar-empty-hint";
    empty.textContent = query ? "No matching Side Chats." : "No saved Side Chats.";
    chatList.append(empty);
  }
  sideChatSection.append(chatList);
  frag.append(sideChatSection);

  // The extension already has native Source Control and Explorer views.
  if (model.hostKind === "vscode") return frag;

  // 3. Modified Files section (`[file-icon] basename   dir/path`)
  const modifiedSection = document.createElement("section");
  modifiedSection.className = "right-sidebar-section";
  modifiedSection.appendChild(createSectionHeader("Modified Files", model.totalModifiedCount));

  if (model.modifiedFiles.length === 0) {
    const empty = document.createElement("div");
    empty.className = "right-sidebar-empty-hint";
    empty.textContent = model.searchQuery.trim()
      ? "No matching modified files."
      : "No modified files in this session yet.";
    modifiedSection.appendChild(empty);
  } else {
    const list = document.createElement("div");
    list.className = "right-sidebar-section-list";
    for (const file of model.modifiedFiles) {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "right-sidebar-modified-row";
      row.title = file.path;

      const iconSrc = resolveDevToolFileIcon(file.path);
      if (iconSrc) {
        const img = document.createElement("img");
        img.className = "right-sidebar-file-icon";
        img.src = iconSrc;
        img.alt = "";
        img.setAttribute("aria-hidden", "true");
        row.appendChild(img);
      } else {
        row.appendChild(createIcon("icon-right-sidebar-open-file"));
      }

      const nameEl = document.createElement("span");
      nameEl.className = "right-sidebar-modified-name";
      nameEl.textContent = file.fileName;
      row.appendChild(nameEl);

      if (file.dirPath) {
        const dirEl = document.createElement("span");
        dirEl.className = "right-sidebar-modified-dir";
        dirEl.textContent = file.dirPath;
        row.appendChild(dirEl);
      }

      row.addEventListener("click", () => {
        rightSidebarState.openTab({
          kind: "explorer",
          filePath: file.path,
        });
      });
      list.appendChild(row);
    }
    modifiedSection.appendChild(list);
  }
  frag.appendChild(modifiedSection);

  return frag;
}

/**
 * Renders the Right Sidebar Empty State inside `#right-sidebar-main`,
 * preserving `#right-sidebar-search-input` across filter updates so focus stays intact.
 */
export function renderRightSidebarEmptyState(
  container: HTMLElement,
  model: RightSidebarDisplayModel,
): void {
  let shell = container.querySelector<HTMLElement>(".right-sidebar-empty-shell");
  let sectionsWrap = container.querySelector<HTMLElement>(".right-sidebar-empty-sections");
  let inputEl = document.getElementById("right-sidebar-search-input") as HTMLInputElement | null;
  let clearBtn = document.getElementById("btn-right-sidebar-clear") as HTMLButtonElement | null;

  if (!shell || !sectionsWrap || !inputEl) {
    container.replaceChildren();

    shell = document.createElement("div");
    shell.className = "right-sidebar-empty-shell";

    // Omnibox row inside Empty State (`Search or enter a URL` + `⋮`)
    const omniboxRow = document.createElement("div");
    omniboxRow.className = "right-sidebar-empty-omnibox-row";

    const searchBox = document.createElement("div");
    searchBox.className = "right-sidebar-omnibox";
    searchBox.appendChild(createIcon("icon-right-sidebar-search"));

    inputEl = document.createElement("input");
    inputEl.id = "right-sidebar-search-input";
    inputEl.className = "right-sidebar-search-input";
    inputEl.type = "text";
    inputEl.placeholder =
      model.hostKind === "desktop" ? "Search or enter a URL" : "Search artifacts";
    inputEl.setAttribute("aria-label", inputEl.placeholder);
    inputEl.autocomplete = "off";
    inputEl.spellcheck = false;

    inputEl.addEventListener("input", () => {
      rightSidebarState.setSearchQuery(inputEl?.value ?? "");
    });

    inputEl.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Escape" && inputEl && inputEl.value) {
        event.preventDefault();
        event.stopPropagation();
        rightSidebarState.setSearchQuery("");
      } else if (model.hostKind === "desktop" && event.key === "Enter" && inputEl) {
        event.preventDefault();
        openBrowser(inputEl.value);
      }
    });

    searchBox.appendChild(inputEl);

    clearBtn = document.createElement("button");
    clearBtn.id = "btn-right-sidebar-clear";
    clearBtn.type = "button";
    clearBtn.className = "right-sidebar-omnibox-clear";
    clearBtn.setAttribute("aria-label", "Clear search");
    clearBtn.hidden = true;
    clearBtn.appendChild(createIcon("icon-right-sidebar-close"));
    clearBtn.addEventListener("click", () => {
      rightSidebarState.setSearchQuery("");
      inputEl?.focus();
    });
    searchBox.appendChild(clearBtn);

    omniboxRow.appendChild(searchBox);

    const moreBtn = document.createElement("button");
    moreBtn.id = "btn-right-sidebar-empty-more";
    moreBtn.type = "button";
    moreBtn.className = "right-sidebar-topbar-btn";
    moreBtn.setAttribute("aria-label", "Right sidebar options");
    moreBtn.setAttribute("aria-haspopup", "menu");
    moreBtn.setAttribute("aria-expanded", "false");
    moreBtn.appendChild(createIcon("icon-right-sidebar-ellipsis-vertical"));
    moreBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      openEmptyOverflowMenu(moreBtn);
    });
    omniboxRow.appendChild(moreBtn);

    shell.appendChild(omniboxRow);

    sectionsWrap = document.createElement("div");
    sectionsWrap.className = "right-sidebar-empty-sections";
    shell.appendChild(sectionsWrap);

    container.appendChild(shell);
  }

  if (inputEl.value !== model.searchQuery) {
    inputEl.value = model.searchQuery;
  }
  if (clearBtn) {
    clearBtn.hidden = model.searchQuery.length === 0;
  }

  sectionsWrap.replaceChildren(buildDynamicSections(model));
}
