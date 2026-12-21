/** Sidebar home and shared conversation sections used by the summary. */
import { openBrowser } from "./browser/browser.js";
import { openAppLink } from "../../shared/links.js";
import {
  createTodoStatusIndicator,
  renderSubagentCard,
} from "../../main-content/messages/asistant/work-group/tool-card-renderers.js";
import { messagesState } from "../../main-content/messages/shared/state.js";
import { createSessionMediaRow } from "./media/media.js";
import { openSavedSideChat } from "./side-question/actions.js";
import { getSideChats } from "./side-question/archive.js";
import { resolveDevToolFileIcon } from "../../main-content/messages/asistant/work-group/tool-file-meta.js";
import { resolveAssetUrl } from "../../shared/host.js";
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

function createSectionHeader(title: string, count: number | string): HTMLElement {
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

const SECTION_PREVIEW_SIZE = 3;
type SessionSurface = "summary" | "sidebar";

// Expansion persists through transcript refreshes. Each surface starts compact
// when the user switches conversations or modes.
const sectionViews: Record<SessionSurface, { key: string; expanded: Set<string> }> = {
  summary: { key: "", expanded: new Set() },
  sidebar: { key: "", expanded: new Set() },
};

/** Every section and action is rendered here for both navigation surfaces. */
export function buildSessionSections(
  model: RightSidebarDisplayModel,
  surface: SessionSurface,
): DocumentFragment {
  const view = sectionViews[surface];
  const key = JSON.stringify([model.mode, model.sessionId]);
  if (key !== view.key) {
    view.key = key;
    view.expanded.clear();
  }
  const sections = document.createDocumentFragment();
  const query = model.searchQuery.trim().toLowerCase();
  const isResearch = model.mode === "research";
  const isCurrent = model.sessionId === messagesState.getSessionId();
  const sources = isCurrent ? messagesState.getSources() : [];
  const todos = !isResearch && isCurrent ? messagesState.getTodos() : [];
  const chats = getSideChats().filter(
    (chat) => chat.mode === model.mode && (!model.sessionId || chat.session_id === model.sessionId),
  );
  const leaveFloatingSummary = (row: HTMLElement): void => {
    if (row.closest('#summary-panel:not([data-layout="docked"])')) appState.setOverviewOpen(false);
  };

  const actions = document.createElement("nav");
  actions.className = "right-sidebar-actions-list";
  actions.setAttribute("aria-label", "Session tools");
  for (const action of model.quickActions) {
    const button = itemButton(action.label, action.iconClass);
    button.className = "right-sidebar-action-row";
    button.setAttribute("aria-pressed", String(model.isOpen && action.isActive));
    button.dataset.rightSidebarAction = action.id;
    button.onclick = () => {
      leaveFloatingSummary(button);
      if (action.id === "browser") {
        if (model.effectiveHostKind === "desktop") openBrowser();
        else openAppLink("https://www.google.com/");
      } else {
        rightSidebarState.openTab({
          kind: mapTargetToTabKind(action.id),
          title: isResearch ? "New Side Chat" : undefined,
        });
        appState.openSummaryTarget(action.id);
      }
    };
    actions.append(button);
  }
  sections.append(actions);

  function section<T>(
    title: string,
    count: number | string,
    items: readonly T[],
    renderRow: (item: T) => HTMLElement,
  ): void {
    if (!items.length) return;

    const container = document.createElement("section");
    container.className = "right-sidebar-section";
    const list = document.createElement("div");
    list.className = "right-sidebar-section-list";
    container.append(createSectionHeader(title, count), list);

    if (items.length <= SECTION_PREVIEW_SIZE) {
      list.append(...items.map(renderRow));
    } else {
      const toggle = document.createElement("button");
      toggle.type = "button";
      toggle.className = "right-sidebar-section-toggle";

      // Preserve the first three rows and focus on the toggle while lazily
      // adding the rest. Hidden media rows never request thumbnail bytes.
      list.append(...items.slice(0, SECTION_PREVIEW_SIZE).map(renderRow));
      const extra = document.createElement("div");
      extra.className = "right-sidebar-section-list";
      const renderExpansion = () => {
        const expanded = view.expanded.has(title);
        toggle.textContent = expanded ? "Show less" : "Show more";
        toggle.setAttribute("aria-expanded", String(expanded));
        toggle.setAttribute("aria-label", `${toggle.textContent} in ${title}`);
        extra.hidden = !expanded;
        if (expanded) extra.replaceChildren(...items.slice(SECTION_PREVIEW_SIZE).map(renderRow));
        else extra.replaceChildren();
      };
      toggle.onclick = () => {
        if (view.expanded.has(title)) view.expanded.delete(title);
        else view.expanded.add(title);
        renderExpansion();
      };
      renderExpansion();
      container.append(extra, toggle);
    }
    sections.append(container);
  }

  if (isResearch) {
    section(
      "Sources",
      sources.length,
      sources.filter((source) =>
        [source.title, source.url].some((value) => value.toLowerCase().includes(query)),
      ),
      (source) => {
        const row = itemButton(source.title || source.url, "icon-right-sidebar-browser");
        row.title = source.url;
        row.onclick = () => {
          leaveFloatingSummary(row);
          openAppLink(source.url);
        };
        return row;
      },
    );
  } else {
    section(
      "Sub Agents",
      model.subAgents.length,
      model.subAgents.filter((agent) =>
        [agent.tool_title, agent.tool_args].some((value) => value?.toLowerCase().includes(query)),
      ),
      renderSubagentCard,
    );
  }

  // Mobile shows todos inline only (no Summary Panel section).
  if (!isResearch && model.effectiveHostKind !== "mobile" && todos.length > 0) {
    const completed = todos.filter((t) => t.status === "completed").length;
    const filteredTodos = todos.filter((todo) =>
      [todo.content, todo.status, todo.id].some((v) => v.toLowerCase().includes(query)),
    );
    section("Todos", `${completed}/${todos.length}`, filteredTodos, (todo) => {
      const row = document.createElement("div");
      row.className = `todo-item-row right-sidebar-todo-row status-${todo.status}`;
      row.appendChild(createTodoStatusIndicator(todo.status));
      const label = document.createElement("span");
      label.className = "todo-item-text";
      label.textContent = todo.content;
      row.appendChild(label);
      return row;
    });
  }

  section("Artifacts", model.totalArtifactCount, model.artifacts, (artifact) => {
    const row = itemButton(
      artifact.title,
      artifact.kind === "walkthrough"
        ? "icon-right-sidebar-walkthrough"
        : "icon-right-sidebar-plan",
    );
    row.title = artifact.path;
    row.onclick = () => {
      leaveFloatingSummary(row);
      rightSidebarState.openTab({
        kind: "artifacts",
        title: artifact.title,
        filePath: artifact.path,
      });
      appState.setRightSidebarOpen(true);
    };
    return row;
  });

  if (!isResearch && model.totalBackgroundTaskCount > 0) {
    section("Background Tasks", model.totalBackgroundTaskCount, model.backgroundTasks, (task) => {
      const row = document.createElement("div");
      row.className = `right-sidebar-item-row right-sidebar-task-row status-${task.status}`;
      row.title = `${task.taskId}: ${task.command}`;

      if (task.status === "running") {
        const spinner = document.createElement("img");
        spinner.className = "right-sidebar-task-spinner";
        spinner.src = resolveAssetUrl("./assets/icons/animations/loading.svg");
        spinner.alt = "Running";
        row.appendChild(spinner);
      } else {
        const check = document.createElement("span");
        check.className = "ui-icon icon-right-sidebar-check";
        check.setAttribute("aria-hidden", "true");
        row.appendChild(check);
      }

      const label = document.createElement("span");
      label.className = "right-sidebar-item-title";
      label.textContent = task.command;
      row.appendChild(label);
      return row;
    });
  }

  function appendChats(): void {
    section(
      isResearch ? "Side Chat" : "Side Chats",
      chats.length,
      chats.filter((chat) => chat.title.toLowerCase().includes(query)),
      (chat) => {
        const row = itemButton(chat.title, "icon-right-sidebar-side-question");
        row.dataset.sideChatId = chat.thread_id;
        row.onclick = () => {
          leaveFloatingSummary(row);
          void openSavedSideChat(chat);
        };
        return row;
      },
    );
  }

  if (!isResearch) appendChats();
  const sessionId = model.sessionId;
  if (sessionId) {
    section("Media", model.totalMediaCount, model.media, (item) =>
      createSessionMediaRow(sessionId, item),
    );
  }
  if (isResearch) appendChats();

  if (!isResearch && model.effectiveHostKind !== "vscode") {
    section("Modified Files", model.totalModifiedCount, model.modifiedFiles, (file) => {
      const row = itemButton(file.fileName, "icon-right-sidebar-open-file");
      row.className = "right-sidebar-modified-row";
      row.title = file.path;
      const name = row.querySelector(".right-sidebar-item-title");
      name?.classList.replace("right-sidebar-item-title", "right-sidebar-modified-name");
      const iconSrc = resolveDevToolFileIcon(file.path);
      if (iconSrc) {
        const icon = document.createElement("img");
        icon.className = "right-sidebar-file-icon";
        icon.src = iconSrc;
        icon.alt = "";
        row.firstElementChild?.replaceWith(icon);
      }
      if (file.dirPath) {
        const directory = document.createElement("span");
        directory.className = "right-sidebar-modified-dir";
        directory.textContent = file.dirPath;
        row.append(directory);
      }
      row.onclick = () => {
        leaveFloatingSummary(row);
        rightSidebarState.openTab({ kind: "explorer", filePath: file.path });
        appState.openSummaryTarget("files");
      };
      return row;
    });
  }

  return sections;
}

function itemButton(title: string, iconClass: string): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "right-sidebar-item-row";
  const text = document.createElement("span");
  text.className = "right-sidebar-item-title";
  text.textContent = title;
  button.append(createIcon(iconClass), text);
  return button;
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
      model.effectiveHostKind === "desktop" ? "Search or enter a URL" : "Search session";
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
      } else if (model.effectiveHostKind === "desktop" && event.key === "Enter" && inputEl) {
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

  sectionsWrap.replaceChildren(buildSessionSections(model, "sidebar"));
}
