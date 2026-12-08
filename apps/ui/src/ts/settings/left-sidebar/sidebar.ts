/**
 * Settings Navigation Sidebar Controller (`apps/ui/src/ts/settings/left-sidebar/sidebar.ts`).
 *
 * - Wide surfaces (`desktop`, `vscode` tab, `chrome` tab): docked left navigation column.
 * - Mobile (`mobile`): full-width category index page; tapping a category opens its
 *   detail view via `settingsState.setMobileView("detail")`.
 */

import { appState } from "../../shared/state.js";
import type { HostKind } from "../../shared/types.js";
import { createDesktopOnlyBadge } from "../dom.js";
import { getCategoryAvailability, settingsState } from "../state.js";
import { SETTINGS_CATEGORIES } from "./categories.js";

/** Renders and wires the Settings navigation sidebar inside `sidebarEl`. */
export function mountSettingsSidebar(sidebarEl: HTMLElement, host: HostKind): void {
  sidebarEl.replaceChildren();

  // Top header row (shows title + Close `×` on Mobile Categories index page)
  const mobileTopbar = document.createElement("div");
  mobileTopbar.className = "settings-mobile-cat-header";

  const titleEl = document.createElement("h2");
  titleEl.className = "settings-mobile-cat-title";
  titleEl.textContent = "Operon Settings";
  mobileTopbar.appendChild(titleEl);

  const mobileCloseBtn = document.createElement("button");
  mobileCloseBtn.type = "button";
  mobileCloseBtn.className = "settings-close-btn";
  mobileCloseBtn.title = "Close Settings";
  mobileCloseBtn.setAttribute("aria-label", "Close Settings");
  const closeIcon = document.createElement("span");
  closeIcon.className = "ui-icon icon-settings-close";
  closeIcon.setAttribute("aria-hidden", "true");
  mobileCloseBtn.appendChild(closeIcon);
  mobileCloseBtn.addEventListener("click", () => {
    appState.setSettingsOpen(false);
  });
  mobileTopbar.appendChild(mobileCloseBtn);
  sidebarEl.appendChild(mobileTopbar);

  // Sidebar title heading (`Operon Settings`) shown on wide surfaces
  const sidebarHeader = document.createElement("div");
  sidebarHeader.className = "settings-sidebar-header";

  const sidebarTitle = document.createElement("h2");
  sidebarTitle.className = "settings-sidebar-title";
  sidebarTitle.textContent = "Operon Settings";
  sidebarHeader.appendChild(sidebarTitle);
  sidebarEl.appendChild(sidebarHeader);

  const listEl = document.createElement("div");
  listEl.id = "settings-categories-list";
  listEl.className = "settings-categories-list";
  listEl.setAttribute("role", "tablist");
  listEl.setAttribute("aria-label", "Settings categories");
  sidebarEl.appendChild(listEl);

  const renderCategories = () => {
    const snap = settingsState.getSnapshot();
    listEl.replaceChildren();

    for (const cat of SETTINGS_CATEGORIES) {
      const isActive = cat.id === snap.activeTab;
      const availability = getCategoryAvailability(cat.id, host);

      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `settings-tab-item ${isActive ? "is-active" : ""}`;
      btn.dataset.tab = cat.id;
      btn.setAttribute("role", "tab");
      btn.setAttribute("aria-selected", String(isActive));

      const indicator = document.createElement("span");
      indicator.className = "settings-tab-active-indicator";
      indicator.setAttribute("aria-hidden", "true");

      const icon = document.createElement("span");
      icon.className = `ui-icon ${cat.iconClass} settings-tab-icon`;
      icon.setAttribute("aria-hidden", "true");

      const textCol = document.createElement("span");
      textCol.className = "settings-tab-text";

      const labelRow = document.createElement("span");
      labelRow.className = "settings-tab-label-row";

      const label = document.createElement("span");
      label.className = "settings-tab-label";
      label.textContent = cat.label;
      labelRow.appendChild(label);

      if (availability.badgeLabel) {
        labelRow.appendChild(createDesktopOnlyBadge(availability.badgeLabel));
      }

      textCol.appendChild(labelRow);

      // Mobile category index displays concise description + chevron like a native settings list
      const desc = document.createElement("span");
      desc.className = "settings-tab-mobile-desc";
      desc.textContent = cat.description;
      textCol.appendChild(desc);

      const chevron = document.createElement("span");
      chevron.className = "ui-icon icon-settings-chevron-right settings-tab-mobile-chevron";
      chevron.setAttribute("aria-hidden", "true");

      btn.appendChild(indicator);
      btn.appendChild(icon);
      btn.appendChild(textCol);
      btn.appendChild(chevron);

      btn.addEventListener("click", () => {
        settingsState.setActiveTab(cat.id);
        appState.setActiveSettingsTab(cat.id);
        if (host === "mobile") {
          settingsState.setMobileView("detail");
        }
      });

      listEl.appendChild(btn);
    }
  };

  // Keyboard Up/Down navigation when Settings is open
  window.addEventListener("keydown", (event: KeyboardEvent) => {
    if (!appState.getSettingsOpen()) {
      return;
    }
    const target = event.target;
    if (
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement
    ) {
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") {
      return;
    }
    event.preventDefault();
    const currentIdx = SETTINGS_CATEGORIES.findIndex((c) => c.id === settingsState.getActiveTab());
    const offset = event.key === "ArrowDown" ? 1 : -1;
    const nextIdx =
      (Math.max(0, currentIdx) + offset + SETTINGS_CATEGORIES.length) % SETTINGS_CATEGORIES.length;
    const nextCat = SETTINGS_CATEGORIES[nextIdx];
    if (nextCat) {
      settingsState.setActiveTab(nextCat.id);
      appState.setActiveSettingsTab(nextCat.id);
    }
  });

  settingsState.subscribe(() => {
    renderCategories();
  });

  renderCategories();
}
