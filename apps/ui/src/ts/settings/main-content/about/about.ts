/**
 * About Settings Panel (`apps/ui/src/ts/settings/main-content/about/about.ts`).
 *
 * Displays:
 * 1. Header banner
 * 2. Runtime & Capabilities specifications (`system.info`)
 * 3. Repository `README.md` Markdown preview (fetched from GitHub raw with
 *    bundled `readmeData.js` fallback for strict-CSP/offline surfaces)
 * 4. Bottom external links row (`GitHub`, `Documentation`, `Report Issue`)
 */

import { renderMarkdownIntoElement } from "../../../main-content/messages/markdown/markdown.js";
import type { HostKind, SettingsBundle, SystemInfoResult } from "../../../shared/types.js";
import { createSettingsCard, createSettingsHeaderBanner } from "../../dom.js";
import { getSystemInfoIpc, openExternalUrlIpc } from "./ipc.js";
import bundledReadmeMarkdown from "./readmeData.js";
import { OPERON_DOCS_URL, OPERON_GITHUB_URL, OPERON_ISSUES_URL } from "./types.js";

const REPO_RAW_README_URL = "https://raw.githubusercontent.com/lukagray-dev/Operon/main/README.md";

let cachedSystemInfo: SystemInfoResult | null = null;
let cachedRemoteReadme: string | null = null;

async function fetchRepoReadmeMarkdown(host: HostKind): Promise<string> {
  if (cachedRemoteReadme !== null) {
    return cachedRemoteReadme;
  }

  // VS Code and Chrome WebViews enforce strict `connect-src 'self'` CSPs; skip remote fetch
  // there so the console stays free of CSP violation errors and use the bundled README directly.
  if (host === "vscode" || host === "chrome") {
    return bundledReadmeMarkdown;
  }

  try {
    if (typeof fetch === "function") {
      const response = await fetch(REPO_RAW_README_URL, { cache: "no-store" });
      if (response.ok) {
        const text = await response.text();
        if (text.trim().length > 0) {
          cachedRemoteReadme = text;
          return text;
        }
      }
    }
  } catch {
    // Expected on strict-CSP WebViews (VS Code / Chrome) or offline devices; fall back to bundled README.
  }

  return bundledReadmeMarkdown;
}

/** Renders the About panel and refreshes `system.info` + repo `README.md`. */
export function renderAboutPanel(
  container: HTMLElement,
  _bundle: SettingsBundle,
  host: HostKind,
): void {
  container.replaceChildren();

  container.appendChild(
    createSettingsHeaderBanner({
      iconClass: "icon-settings-about",
      title: "About Operon",
      description:
        "Lightweight Rust core + shared static UI across Desktop, Mobile, VS Code, and Chrome.",
    }),
  );

  // Technical Specifications Card (`Runtime & Capabilities`)
  const { card: specsCard } = createSettingsCard("Runtime & Capabilities");
  const specsList = document.createElement("div");
  specsList.className = "about-specs-list";
  specsCard.appendChild(specsList);
  container.appendChild(specsCard);

  const renderSpecs = (info: SystemInfoResult | null) => {
    specsList.replaceChildren();

    const caps = info?.capabilities;
    const capSummary = caps
      ? [
          caps.has_shell ? "Shell" : null,
          caps.has_browser ? "Browser" : null,
          caps.has_connectors ? "Connectors" : null,
          caps.has_remote ? "Remote" : null,
        ]
          .filter(Boolean)
          .join(" · ")
      : "Loading...";

    const rows: Array<[string, string]> = [
      ["Version", info?.version ?? "0.1.0"],
      ["Host Surface", host],
      ["Operating System", info?.os ?? "Detecting..."],
      ["Data Directory", info?.operon_home ?? "~/.operon"],
      ["Surface Capabilities", capSummary],
      ["UI Architecture", "Static TypeScript + Liquid Glass CSS"],
    ];

    for (const [k, v] of rows) {
      const row = document.createElement("div");
      row.className = "about-spec-row";
      const keyEl = document.createElement("span");
      keyEl.className = "about-spec-key";
      keyEl.textContent = k;
      const valEl = document.createElement("span");
      valEl.className = "about-spec-value";
      valEl.textContent = v;
      row.appendChild(keyEl);
      row.appendChild(valEl);
      specsList.appendChild(row);
    }
  };

  renderSpecs(cachedSystemInfo);

  void getSystemInfoIpc()
    .then((info) => {
      cachedSystemInfo = info;
      if (container.isConnected) {
        renderSpecs(info);
      }
    })
    .catch((err) => {
      console.warn("[AboutSettings] system.info failed:", err);
    });

  // Repository README Preview Card
  const { card: readmeCard } = createSettingsCard();
  const readmeHeader = document.createElement("div");
  readmeHeader.className = "settings-card-header";

  const readmeTitle = document.createElement("span");
  readmeTitle.textContent = "Repository README";

  const refreshReadmeBtn = document.createElement("button");
  refreshReadmeBtn.type = "button";
  refreshReadmeBtn.className = "about-readme-refresh-btn";
  refreshReadmeBtn.title = "Refresh README";
  refreshReadmeBtn.setAttribute("aria-label", "Refresh repository README");
  const refreshIcon = document.createElement("span");
  refreshIcon.className = "ui-icon icon-settings-refresh";
  refreshIcon.setAttribute("aria-hidden", "true");
  refreshReadmeBtn.appendChild(refreshIcon);

  readmeHeader.appendChild(readmeTitle);
  readmeHeader.appendChild(refreshReadmeBtn);
  readmeCard.appendChild(readmeHeader);

  const readmeDiv = document.createElement("div");
  readmeDiv.className = "settings-card-divider";
  readmeCard.appendChild(readmeDiv);

  const readmeBody = document.createElement("div");
  readmeBody.className = "about-readme-body markdown-body";
  readmeBody.textContent = "Loading repository README.md...";
  readmeCard.appendChild(readmeBody);
  container.appendChild(readmeCard);

  const loadReadmePreview = async (forceRefresh = false) => {
    if (forceRefresh) {
      cachedRemoteReadme = null;
      readmeBody.textContent = "Refreshing repository README.md...";
    }
    const markdown = await fetchRepoReadmeMarkdown(host);
    if (!container.isConnected) {
      return;
    }
    if (!markdown.trim()) {
      readmeBody.replaceChildren();
      const emptyEl = document.createElement("div");
      emptyEl.className = "about-readme-empty";
      emptyEl.textContent = "Repository README.md is empty or unavailable offline.";
      readmeBody.appendChild(emptyEl);
      return;
    }
    renderMarkdownIntoElement(readmeBody, markdown, {
      enhanceCodeBlocks: true,
      highlightSyntax: true,
      showLineNumbers: false,
      renderMath: true,
      interceptLinks: true,
    });
  };

  refreshReadmeBtn.addEventListener("click", () => {
    void loadReadmePreview(true);
  });

  void loadReadmePreview(false);

  // External Links Row (kept unchanged at bottom)
  const linksRow = document.createElement("div");
  linksRow.className = "about-links-row";

  const links: Array<{ label: string; iconClass: string; url: string }> = [
    { label: "GitHub", iconClass: "icon-settings-github", url: OPERON_GITHUB_URL },
    { label: "Documentation", iconClass: "icon-settings-docs", url: OPERON_DOCS_URL },
    { label: "Report Issue", iconClass: "icon-settings-issues", url: OPERON_ISSUES_URL },
  ];

  for (const link of links) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "about-link-btn";

    const icon = document.createElement("span");
    icon.className = `ui-icon ${link.iconClass}`;
    icon.setAttribute("aria-hidden", "true");

    const text = document.createElement("span");
    text.textContent = link.label;

    const extIcon = document.createElement("span");
    extIcon.className = "ui-icon icon-settings-external-link about-link-ext";
    extIcon.setAttribute("aria-hidden", "true");

    btn.appendChild(icon);
    btn.appendChild(text);
    btn.appendChild(extIcon);
    btn.addEventListener("click", () => {
      void openExternalUrlIpc(link.url).catch((err) => {
        console.warn("[AboutSettings] openExternalUrl failed:", err);
      });
    });
    linksRow.appendChild(btn);
  }

  container.appendChild(linksRow);
}
