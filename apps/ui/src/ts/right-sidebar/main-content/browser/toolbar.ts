import { browserAction, browserTab, navigateBrowser } from "./browser.js";

import { createBrowserPanels } from "./panelController.js";

const iconRoot = () => new URL("./assets/icons/", document.baseURI).href;

/** Build controls once per visible tab. Native state updates must preserve input focus. */

export function renderBrowserToolbar(container: HTMLElement, tabId: string): void {
  if (container.firstElementChild?.getAttribute("data-browser-tab") === tabId) return;

  const toolbar = document.createElement("div");

  toolbar.className = "browser-toolbar";

  toolbar.dataset.browserTab = tabId;

  toolbar.setAttribute("role", "toolbar");

  toolbar.setAttribute("aria-label", "Browser");

  function button(label: string, icon: string, click: () => void): HTMLButtonElement {
    const control = document.createElement("button");

    control.type = "button";

    control.className = "right-sidebar-topbar-btn browser-control";

    control.setAttribute("aria-label", label);

    control.title = label;

    const glyph = document.createElement("span");

    glyph.className = "browser-icon";

    glyph.style.setProperty("--browser-icon", `url("${iconRoot()}${icon}.svg")`);

    glyph.setAttribute("aria-hidden", "true");

    control.append(glyph);

    control.onclick = click;

    return control;
  }

  const back = button("Back", "titlebar/arrow-left", () => void browserAction(tabId, "back"));

  const forward = button(
    "Forward",
    "titlebar/arrow-right",
    () => void browserAction(tabId, "forward"),
  );

  const reload = button("Reload", "right-sidebar/refresh-cw", () => {
    void browserAction(tabId, browserTab(tabId).page?.loading ? "stop" : "reload");
  });

  const address = document.createElement("form");

  address.className = "browser-address";

  const field = document.createElement("input");

  field.type = "text";

  field.spellcheck = false;

  field.autocomplete = "off";

  field.placeholder = "Search or enter an address";

  field.setAttribute("aria-label", field.placeholder);

  const unsubscribe = new AbortController();
  const panels = createBrowserPanels(
    tabId,
    toolbar,
    () => browserTab(tabId).page?.url || "",
    unsubscribe.signal,
  );
  let editingAddress = false;
  field.addEventListener("input", () => {
    editingAddress = true;
  });
  field.addEventListener("blur", () => {
    editingAddress = false;
    refresh();
  });
  const site = button("View site information", "settings/sliders-horizontal", () => {
    panels.toggle(site, "site");
  });
  const downloads = button("Downloads", "settings/download", () => {
    panels.toggle(downloads, "downloads");
  });

  const inspect = button("Inspect element to comment", "right-sidebar/target", () => {
    panels.dismiss();

    void browserAction(tabId, "inspect");
  });

  const screenshot = button("Add screenshot to conversation", "right-sidebar/camera", () => {
    panels.dismiss();

    void browserAction(tabId, "screenshot");
  });

  const external = button("Open in external browser", "right-sidebar/external-link", () => {
    void browserAction(tabId, "external");
  });

  for (const control of [site, downloads]) control.setAttribute("aria-expanded", "false");

  address.append(site, field);

  address.onsubmit = (event) => {
    event.preventDefault();

    panels.dismiss();

    void navigateBrowser(tabId, field.value).then(() => {
      if (toolbar.isConnected && !browserTab(tabId).error) field.blur();

      refresh();
    });
  };

  function onKey(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;

    if (event.target === field) {
      field.value = browserTab(tabId).page?.url || "";

      field.blur();

      event.stopPropagation();
    }
  }

  function refresh(): void {
    const { page, inspect: picking, error } = browserTab(tabId);

    if (!editingAddress) field.value = page?.url || "";

    field.setAttribute("aria-invalid", String(!!error));

    back.disabled = !page?.back;

    forward.disabled = !page?.forward;

    reload.disabled = !page;

    const reloadLabel = page?.loading ? "Stop loading" : "Reload";

    reload.setAttribute("aria-label", reloadLabel);

    reload.title = reloadLabel;

    reload.querySelector<HTMLElement>(".browser-icon")?.style.setProperty(
      "--browser-icon",

      `url("${iconRoot()}right-sidebar/${page?.loading ? "x" : "refresh-cw"}.svg")`,
    );

    inspect.disabled = !page?.url || !!page.loading || !!page.error;

    inspect.setAttribute("aria-pressed", String(picking));

    inspect.title = picking ? "Cancel element selection (Escape)" : "Inspect element to comment";

    screenshot.disabled = !page?.url || !!page.loading || !!page.error || picking;

    external.disabled = !page?.url;
    site.disabled = !page?.url || !!page.loading;
    panels.refresh();
  }

  toolbar.addEventListener("keydown", onKey);

  toolbar.append(back, forward, reload, address, downloads, inspect, screenshot, external);

  const parent = container;

  container.replaceChildren(toolbar);

  document.addEventListener(
    "operon-browser-change",
    () => {
      if (parent.firstElementChild !== toolbar || container.hidden) {
        panels.dismiss();

        unsubscribe.abort();

        return;
      }

      refresh();
    },
    { signal: unsubscribe.signal },
  );

  refresh();
}
