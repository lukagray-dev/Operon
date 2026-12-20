/**
 * Browser Settings Panel (`apps/ui/src/ts/settings/main-content/browser/browser.ts`).
 *
 * Host-aware preferences stored in `~/.operon/config/config.json -> browser`:
 * - Agent Browser Tools (`Execute agent tools in`, MCP env note, link to Permissions)
 * - Browsing & Links (`Open links in`, default search engine, Desktop start page URL)
 * - Downloads & Popups (Desktop built-in WebView browser)
 * - Privacy & Developer (persistent profile toggle, DevTools toggle, Clear cookies & site data)
 */

import { showConfirmDialog } from "../../../shared/dialog.js";
import { appState, createDefaultBrowserConfig } from "../../../shared/state.js";
import type {
  AgentBrowserTarget,
  AppBrowserConfig,
  BrowserLinkTarget,
  BrowserPopupPolicy,
  BrowserSearchEngine,
  HostKind,
  SettingsBundle,
} from "../../../shared/types.js";
import {
  createSettingsCard,
  createSettingsPageHeading,
  createSettingsRow,
  createToggleSwitch,
} from "../../dom.js";
import { pickDirectoryWithFallback } from "../../ipc.js";
import { settingsState } from "../../state.js";
import { clearAllBrowserDataIpc, persistBrowserAppConfigIpc } from "./ipc.js";

function cloneBrowserConfig(bundle: SettingsBundle): AppBrowserConfig {
  return {
    ...createDefaultBrowserConfig(),
    ...(bundle.app.browser ?? {}),
  };
}

function createSelectControl<T extends string>(
  options: Array<{ value: T; label: string; disabled?: boolean }>,
  current: T,
  ariaLabel: string,
  onChange: (value: T) => void,
): HTMLSelectElement {
  const select = document.createElement("select");
  select.className = "settings-select";
  select.setAttribute("aria-label", ariaLabel);
  for (const opt of options) {
    const option = document.createElement("option");
    option.value = opt.value;
    option.textContent = opt.label;
    option.disabled = Boolean(opt.disabled);
    option.selected = opt.value === current;
    select.appendChild(option);
  }
  select.addEventListener("change", () => {
    onChange(select.value as T);
  });
  return select;
}

/** Renders the host-aware Browser settings panel inside `container`. */
export function renderBrowserPanel(
  container: HTMLElement,
  bundle: SettingsBundle,
  host: HostKind,
): void {
  container.replaceChildren();
  container.appendChild(createSettingsPageHeading("Browser"));

  const isDesktop = host === "desktop";
  const isVscode = host === "vscode";
  const isChrome = host === "chrome";
  const isMobile = host === "mobile";

  const working: AppBrowserConfig = cloneBrowserConfig(bundle);
  let statusEl: HTMLElement | null = null;

  const setStatus = (text: string, isError = false) => {
    if (!statusEl) return;
    statusEl.textContent = text;
    statusEl.classList.toggle("is-error", isError);
    statusEl.hidden = !text;
  };

  const persist = async (): Promise<void> => {
    const nextApp = {
      ...bundle.app,
      browser: { ...working },
    };
    try {
      const res = await persistBrowserAppConfigIpc(nextApp);
      bundle.app = res.app;
      appState.setBrowserPreferences(res.app.browser);
      settingsState.setBundle({ ...bundle });
      setStatus("Saved");
    } catch (err) {
      setStatus(err instanceof Error ? err.message : String(err), true);
    }
  };

  if (isMobile) {
    const { card } = createSettingsCard("Work Host Browser", "Runs on Work host");
    const badge = document.createElement("span");
    badge.className = "settings-surface-badge";
    badge.textContent = "Work host";
    card.appendChild(
      createSettingsRow({
        title: "Managed on Desktop, VS Code, or Chrome",
        description:
          "Browser settings apply to Work hosts that support browser tabs or automation.",
        control: badge,
      }),
    );
    container.appendChild(card);
    return;
  }

  // 1. Agent Browser Tools
  const agentCard = createSettingsCard("Agent Browser Tools");
  const targetOptions: Array<{ value: AgentBrowserTarget; label: string; disabled?: boolean }> =
    isDesktop
      ? [
          { value: "builtin", label: "Operon's built-in browser" },
          { value: "external", label: "External Browser" },
        ]
      : isVscode
        ? [
            { value: "external", label: "External Browser" },
            {
              value: "builtin",
              label: "VS Code's built-in browser (unavailable)",
              disabled: true,
            },
          ]
        : [
            { value: "builtin", label: "This Chrome browser" },
            { value: "external", label: "External Browser" },
          ];

  const effectiveTarget: AgentBrowserTarget = isVscode ? "external" : working.agent_browser_target;
  const targetDesc = isVscode
    ? "VS Code's Simple Browser does not expose DOM automation APIs, so interactive browser tools run in External Browser (CDP). Third-party MCP servers receive OPERON_BROWSER_TARGET hints."
    : isChrome
      ? "Controls where agent browser_* tools execute. Third-party MCP servers receive OPERON_BROWSER_TARGET hints."
      : "Controls where agent browser_* tools execute. External MCP servers receive OPERON_BROWSER_TARGET hints (some manage their own browser engine).";

  agentCard.card.appendChild(
    createSettingsRow({
      title: "Execute agent tools in",
      description: targetDesc,
      control: createSelectControl(
        targetOptions,
        effectiveTarget,
        "Execute agent tools in",
        (value) => {
          working.agent_browser_target = value;
          void persist();
        },
      ),
    }),
  );

  if (isDesktop || isVscode) {
    agentCard.appendDivider();
    const headlessDesc = isDesktop
      ? "When enabled, agent browser tools run in the background without opening the right sidebar or a browser window."
      : "When enabled, newly launched External Browser (CDP) sessions run with --headless=new and no visible window.";
    agentCard.card.appendChild(
      createSettingsRow({
        title: "Headless browser",
        description: headlessDesc,
        control: createToggleSwitch({
          checked: Boolean(working.headless_browser),
          ariaLabel: "Headless browser",
          onChange: (checked) => {
            working.headless_browser = checked;
            void persist();
          },
        }),
      }),
    );
  }
  agentCard.appendDivider();

  const managePermsBtn = document.createElement("button");
  managePermsBtn.type = "button";
  managePermsBtn.className = "settings-link-btn";
  managePermsBtn.textContent = "Manage tool permissions";
  managePermsBtn.addEventListener("click", () => {
    settingsState.setActiveTab("permissions");
    appState.setActiveSettingsTab("permissions");
  });
  agentCard.card.appendChild(
    createSettingsRow({
      title: "Agent tool permissions",
      description:
        "Configure Allow / Ask / Deny rules for browser_tabs, navigate, click, fill, and scroll.",
      control: managePermsBtn,
    }),
  );
  container.appendChild(agentCard.card);

  // 2. Browsing & Links (Desktop & VS Code)
  if (isDesktop || isVscode) {
    const linksCard = createSettingsCard("Browsing & Links");
    const linkLabel = isDesktop ? "Operon's built-in browser" : "VS Code's built-in browser";
    linksCard.card.appendChild(
      createSettingsRow({
        title: "Open links in",
        description: "Choose where web links clicked inside chats and citations open.",
        control: createSelectControl<BrowserLinkTarget>(
          [
            { value: "builtin", label: linkLabel },
            { value: "external", label: "External Browser" },
          ],
          working.open_links_in,
          "Open links in",
          (value) => {
            working.open_links_in = value;
            void persist();
          },
        ),
      }),
    );

    if (isDesktop) {
      linksCard.appendDivider();
      const customSearchRow = document.createElement("div");
      customSearchRow.hidden = working.search_engine !== "custom";

      const customInput = document.createElement("input");
      customInput.type = "url";
      customInput.className = "settings-input settings-url-input";
      customInput.placeholder = "https://example.com/search?q={query}";
      customInput.value = working.custom_search_url;
      customInput.setAttribute("aria-label", "Custom search URL template");
      customInput.addEventListener("change", () => {
        working.custom_search_url = customInput.value.trim();
        void persist();
      });

      customSearchRow.appendChild(
        createSettingsRow({
          title: "Custom search URL",
          description: "Must use http:// or https:// and include the {query} placeholder.",
          control: customInput,
        }),
      );

      linksCard.card.appendChild(
        createSettingsRow({
          title: "Default search engine",
          description: "Used when entering non-URL search queries in the built-in browser bar.",
          control: createSelectControl<BrowserSearchEngine>(
            [
              { value: "google", label: "Google" },
              { value: "duckduckgo", label: "DuckDuckGo" },
              { value: "bing", label: "Bing" },
              { value: "custom", label: "Custom" },
            ],
            working.search_engine,
            "Default search engine",
            (value) => {
              working.search_engine = value;
              customSearchRow.hidden = value !== "custom";
              if (value !== "custom" || working.custom_search_url.includes("{query}")) {
                void persist();
              }
            },
          ),
        }),
      );
      linksCard.card.appendChild(customSearchRow);

      linksCard.appendDivider();
      const homeInput = document.createElement("input");
      homeInput.type = "url";
      homeInput.className = "settings-input settings-url-input";
      homeInput.placeholder = "https://www.google.com/";
      homeInput.value = working.home_url;
      homeInput.setAttribute("aria-label", "Start page URL");
      homeInput.addEventListener("change", () => {
        working.home_url = homeInput.value.trim();
        void persist();
      });
      linksCard.card.appendChild(
        createSettingsRow({
          title: "Start page URL",
          description: "Opened when launching a blank tab in Operon's built-in browser.",
          control: homeInput,
        }),
      );
    }

    container.appendChild(linksCard.card);
  }

  // 3. Downloads & Popups (Desktop only)
  if (isDesktop) {
    const dlCard = createSettingsCard("Downloads & Popups");
    const folderRowWrap = document.createElement("div");
    folderRowWrap.hidden = working.ask_download_location;

    const folderValue = document.createElement("span");
    folderValue.className = "settings-row-desc";
    folderValue.textContent = working.default_download_dir || "System Downloads folder";

    const pickFolderBtn = document.createElement("button");
    pickFolderBtn.type = "button";
    pickFolderBtn.className = "settings-btn-secondary";
    pickFolderBtn.textContent = "Choose folder";
    pickFolderBtn.addEventListener("click", () => {
      void pickDirectoryWithFallback({
        title: "Select default download folder",
        defaultPath: working.default_download_dir,
      })
        .then((picked) => {
          if (!picked) return;
          working.default_download_dir = picked;
          folderValue.textContent = picked;
          void persist();
        })
        .catch((err) => setStatus(err instanceof Error ? err.message : String(err), true));
    });
    const folderControl = document.createElement("div");
    folderControl.style.display = "flex";
    folderControl.style.alignItems = "center";
    folderControl.style.gap = "8px";
    folderControl.append(folderValue, pickFolderBtn);

    folderRowWrap.appendChild(
      createSettingsRow({
        title: "Default download folder",
        description: "Used automatically when not asking where to save each file.",
        control: folderControl,
      }),
    );

    dlCard.card.appendChild(
      createSettingsRow({
        title: "Ask where to save each file",
        description: "Prompt with a native folder dialog before every download.",
        control: createToggleSwitch({
          checked: working.ask_download_location,
          ariaLabel: "Ask where to save each file",
          onChange: (checked) => {
            working.ask_download_location = checked;
            folderRowWrap.hidden = checked;
            void persist();
          },
        }),
      }),
    );
    dlCard.card.appendChild(folderRowWrap);

    dlCard.appendDivider();
    dlCard.card.appendChild(
      createSettingsRow({
        title: "Pop-up windows",
        description: "Control how target=_blank and window.open links behave.",
        control: createSelectControl<BrowserPopupPolicy>(
          [
            { value: "block_notify", label: "Block and notify" },
            { value: "new_tab", label: "Open in new tab" },
            { value: "external", label: "Open in external browser" },
          ],
          working.popup_policy,
          "Pop-up windows",
          (value) => {
            working.popup_policy = value;
            void persist();
          },
        ),
      }),
    );
    container.appendChild(dlCard.card);

    // 4. Privacy & Developer (Desktop only)
    const privacyCard = createSettingsCard("Privacy & Developer");
    privacyCard.card.appendChild(
      createSettingsRow({
        title: "Keep cookies and site data",
        description: "Persist sign-ins across sessions. Applies to newly opened tabs.",
        control: createToggleSwitch({
          checked: working.persistent_profile,
          ariaLabel: "Keep cookies and site data",
          onChange: (checked) => {
            working.persistent_profile = checked;
            void persist();
          },
        }),
      }),
    );
    privacyCard.appendDivider();
    privacyCard.card.appendChild(
      createSettingsRow({
        title: "Enable Developer Tools",
        description:
          "Allow inspecting pages inside the built-in browser. Applies to newly opened tabs.",
        control: createToggleSwitch({
          checked: working.devtools_enabled,
          ariaLabel: "Enable Developer Tools",
          onChange: (checked) => {
            working.devtools_enabled = checked;
            void persist();
          },
        }),
      }),
    );
    privacyCard.appendDivider();

    const clearBtn = document.createElement("button");
    clearBtn.type = "button";
    clearBtn.className = "settings-btn-danger-outline";
    clearBtn.textContent = "Clear cookies & site data";
    clearBtn.addEventListener("click", () => {
      void showConfirmDialog({
        title: "Clear cookies and site data?",
        message:
          "This removes cookies and site storage (localStorage, IndexedDB, service workers) from Operon's built-in browser. Cache and history are kept.",
        confirmText: "Clear data",
        cancelText: "Cancel",
        isDanger: true,
        icon: "trash",
      }).then(async (confirmed) => {
        if (!confirmed) return;
        clearBtn.disabled = true;
        try {
          await clearAllBrowserDataIpc();
          setStatus("Cookies and site data cleared.");
        } catch (err) {
          setStatus(err instanceof Error ? err.message : String(err), true);
        } finally {
          clearBtn.disabled = false;
        }
      });
    });

    privacyCard.card.appendChild(
      createSettingsRow({
        title: "Cookies and site data",
        description: "Clear cookies and site storage across all sites (keeps cache and history).",
        control: clearBtn,
      }),
    );
    container.appendChild(privacyCard.card);
  }

  statusEl = document.createElement("div");
  statusEl.className = "settings-row-desc";
  statusEl.setAttribute("role", "status");
  statusEl.hidden = true;
  container.appendChild(statusEl);
}
