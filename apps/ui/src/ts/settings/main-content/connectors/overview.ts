/** Shared directory rows and connector overview for Browse and Installed. */

import type { McpPresentation } from "../../../shared/types.js";
import { openHostLink } from "../../../shared/links.js";
import { createConnectorArtwork } from "./artwork.js";

export function connectorTitle(id: string, presentation?: McpPresentation): string {
  const title = presentation?.title?.trim();
  if (title) return title;
  const name = id.split("/").at(-1) || id;
  // Older manual connectors often used mcp_ as a technical prefix.
  return name
    .replace(/^mcp[_-]+(?=\S)/i, "")
    .replace(/[_-]+/g, " ")
    .replace(/\b\w/g, (letter) => letter.toUpperCase());
}

/** Keep publisher links on HTTPS and leave embedded credentials out of navigation. */
export function connectorLink(raw?: string): URL | null {
  if (!raw) return null;
  try {
    const url = new URL(raw);
    return url.protocol === "https:" && !url.username && !url.password ? url : null;
  } catch {
    return null;
  }
}

export function connectorStatus(label: string, enabled = false): HTMLElement {
  const badge = document.createElement("span");
  badge.className = `settings-status-badge${enabled ? " is-enabled" : ""}`;
  badge.textContent = label;
  return badge;
}

export function createConnectorRow(
  title: string,
  subtitle: string,
  onOpen: (trigger: HTMLButtonElement) => void,
  status: HTMLElement[] = [],
  artwork?: string,
): HTMLButtonElement {
  const row = document.createElement("button");
  row.className = "settings-directory-row";
  row.type = "button";
  const text = document.createElement("span");
  text.className = "settings-directory-text";
  const heading = document.createElement("span");
  heading.className = "settings-directory-title";
  heading.textContent = title;
  const description = document.createElement("span");
  description.className = "settings-directory-description";
  description.textContent = subtitle;
  text.append(heading, description);
  const chevron = document.createElement("span");
  chevron.className = "ui-icon icon-settings-chevron-right settings-directory-chevron";
  chevron.setAttribute("aria-hidden", "true");
  const trailing = document.createElement("span");
  trailing.className = "settings-directory-trailing";
  trailing.append(...status, chevron);
  row.append(createConnectorArtwork(artwork), text, trailing);
  row.onclick = () => onOpen(row);
  return row;
}

export function createConnectorBack(onBack: () => void): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "settings-back-btn connector-back";
  const icon = document.createElement("span");
  icon.className = "ui-icon icon-settings-chevron-left";
  icon.setAttribute("aria-hidden", "true");
  button.append(icon, "Connectors");
  button.onclick = onBack;
  return button;
}

export function createConnectorOverview(options: {
  title: string;
  presentation?: McpPresentation;
  facts: [label: string, value: string][];
  status?: HTMLElement[];
  tools?: string[];
}): HTMLElement {
  const { title, presentation, facts, status = [] } = options;
  const section = document.createElement("section");
  section.className = "settings-overview";
  const header = document.createElement("div");
  header.className = "settings-overview-header";
  const heading = document.createElement("h1");
  heading.textContent = title;
  const identity = document.createElement("div");
  identity.className = "settings-overview-identity";
  identity.append(heading);
  if (presentation?.source) {
    const source = document.createElement("p");
    source.textContent = presentation.source;
    identity.append(source);
  }
  header.append(createConnectorArtwork(presentation?.icon), identity, ...status);
  section.append(header);
  if (presentation?.description?.trim()) {
    const summary = document.createElement("p");
    summary.className = "settings-overview-summary";
    summary.textContent = presentation.description;
    section.append(summary);
  }

  const information = document.createElement("dl");
  information.className = "settings-overview-facts";
  const addFact = (label: string, value: string | Node) => {
    const item = document.createElement("div");
    const term = document.createElement("dt");
    term.textContent = label;
    const detail = document.createElement("dd");
    detail.append(value);
    item.append(term, detail);
    information.append(item);
  };
  for (const [label, value] of facts) addFact(label, value);
  if (presentation?.version) addFact("Version", presentation.version);
  const linkError = document.createElement("p");
  linkError.className = "settings-status-note";
  linkError.setAttribute("role", "status");
  for (const [label, raw] of [
    ["Website", presentation?.website],
    ["Source code", presentation?.repository],
  ] as const) {
    const url = connectorLink(raw);
    if (!url) continue;
    const link = document.createElement("a");
    link.href = url.href;
    link.textContent = url.hostname;
    link.onclick = (event) => {
      event.preventDefault();
      linkError.textContent = "";
      void openHostLink(url.href).catch(() => {
        linkError.textContent = `Couldn’t open ${url.hostname}.`;
      });
    };
    addFact(label, link);
  }
  if (information.childElementCount) section.append(information);
  if (options.tools?.length) {
    const details = document.createElement("details");
    details.className = "settings-overview-tools";
    const summary = document.createElement("summary");
    summary.textContent = `Discovered tools (${options.tools.length})`;
    const list = document.createElement("ul");
    for (const name of options.tools) {
      const item = document.createElement("li");
      item.textContent = name;
      list.append(item);
    }
    details.append(summary, list);
    section.append(details);
  }
  section.append(linkError);
  return section;
}
