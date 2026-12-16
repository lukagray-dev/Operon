import type { PanelModel } from "./panelController.js";

type PanelAction =
  "close" | "dismiss" | "back" | "security" | "data" | "permissions" | "clear" | "reveal";
interface PanelWindow extends Window {
  __operonBrowserPanel?: PanelModel;
  __TAURI_INTERNALS__?: { invoke: (command: string, args: object) => Promise<unknown> };
}

const host = window as PanelWindow;
const root = document.querySelector<HTMLElement>("#browser-panel")!;
let token = 0;
let view: PanelModel["view"] | undefined;

function act(action: PanelAction, id?: number): void {
  void host.__TAURI_INTERNALS__
    ?.invoke("browser_panel_action", { action, id: id ?? null, token })
    .catch(console.warn);
}

function text(tag: string, value: string, className?: string): HTMLElement {
  const element = document.createElement(tag);
  element.textContent = value;
  if (className) element.className = className;
  return element;
}

function icon(name: string): HTMLElement {
  const element = document.createElement("span");
  element.className = "panel-icon";
  element.setAttribute("aria-hidden", "true");
  element.style.setProperty(
    "--icon",
    `url("${new URL(`./assets/icons/${name}.svg`, document.baseURI).href}")`,
  );
  return element;
}

function button(label: string, glyph: string, action: PanelAction, id?: number): HTMLButtonElement {
  const element = document.createElement("button");
  element.type = "button";
  element.setAttribute("aria-label", label);
  element.title = label;
  element.append(icon(glyph));
  element.onclick = () => act(action, id);
  return element;
}

function row(
  label: string,
  glyph: string,
  action: "security" | "data" | "permissions",
): HTMLElement {
  const element = button(label, glyph, action);
  element.className = "panel-row";
  element.append(text("span", label), icon("right-sidebar/chevron-right"));
  return element;
}

function render(model: PanelModel): void {
  const changed = token !== model.token || view !== model.view;
  token = model.token;
  view = model.view;
  document.documentElement.dataset.theme = model.light ? "light" : "dark";

  const url = model.url ? new URL(model.url) : null;
  const security = model.site?.security;
  const encrypted = url?.protocol === "https:";
  const securityLabel =
    security?.state === "secure"
      ? "Connection is secure"
      : encrypted
        ? "HTTPS connection"
        : "Connection is not encrypted";
  const titles = {
    downloads: "Downloads",
    site: url?.host || "Site information",
    security: "Security",
    data: "Cookies and site data",
    permissions: "Site permissions",
  };
  const header = document.createElement("header");
  if (model.view !== "downloads" && model.view !== "site") {
    header.append(button("Back", "titlebar/arrow-left", "back"));
  }
  const title = document.createElement("div");
  title.className = "panel-heading";
  title.append(text("h1", titles[model.view]));
  if (model.view !== "site" && model.view !== "downloads") {
    title.append(text("p", model.view === "security" ? url?.origin || "" : url?.host || ""));
  }
  const close = button("Close", "right-sidebar/x", "close");
  header.append(title, close);
  const content = document.createElement("section");
  content.className = "panel-content";
  switch (model.view) {
    case "downloads":
      if (!model.downloads.length) content.append(text("p", "No recent downloads", "panel-empty"));
      for (const item of model.downloads) {
        const entry = document.createElement("div");
        entry.className = "panel-download";
        const details = document.createElement("div");
        const status = {
          downloading: "Downloading",
          completed: "Complete",
          interrupted: "Interrupted",
          cancelled: "Cancelled",
        };
        details.append(text("strong", item.name), text("p", status[item.status]));
        entry.append(icon("right-sidebar/file-text"), details);
        if (item.status === "completed")
          entry.append(
            button("Open download folder", "right-sidebar/folder-open", "reveal", item.id),
          );
        content.append(entry);
      }
      break;
    case "site":
      content.append(
        row(securityLabel, "right-sidebar/lock", "security"),
        row("Cookies and site data", "right-sidebar/database", "data"),
        row("Site permissions", "settings/sliders-horizontal", "permissions"),
      );
      break;
    case "security": {
      content.append(
        text("strong", securityLabel),
        text(
          "p",
          encrypted
            ? "This page uses HTTPS to encrypt data sent between the browser and the site."
            : "This page uses HTTP. Information sent to the site can be read by others on the network.",
        ),
      );
      const certificate = security?.certificate;
      if (certificate) {
        const details = document.createElement("dl");
        details.className = "panel-certificate";
        const expiry = certificate.validTo ? new Date(certificate.validTo * 1000) : null;
        const fields: [string, string | undefined][] = [
          ["Issued to", certificate.subject],
          ["Issued by", certificate.issuer],
          ["Valid until", expiry?.toLocaleDateString(undefined, { dateStyle: "medium" })],
          ["Protocol", certificate.protocol],
        ];
        for (const [label, value] of fields) {
          if (value) details.append(text("dt", label), text("dd", value));
        }
        if (details.childElementCount) {
          content.append(
            text(
              "strong",
              certificate.error ? "Certificate error" : "Certificate",
              "panel-certificate-title",
            ),
            details,
          );
        }
      }
      break;
    }
    case "data": {
      content.append(
        text(
          "p",
          `Clearing cookies and site data for ${url?.host || "this site"} may sign you out.`,
        ),
      );
      const clear = button("Clear cookies and site data", "right-sidebar/trash", "clear");
      clear.append(text("span", model.busy ? "Clearing…" : "Clear cookies and site data"));
      clear.className = "panel-clear";
      clear.disabled = !!model.busy;
      content.append(clear);
      break;
    }
    case "permissions": {
      const rows = model.site?.permissions;
      if (!rows) {
        content.append(
          text(
            "p",
            model.site
              ? "Permission details are unavailable for this page."
              : "Loading permissions…",
          ),
        );
        break;
      }
      const labels: Record<string, string> = {
        geolocation: "Location",
        camera: "Camera",
        microphone: "Microphone",
        notifications: "Notifications",
      };
      const states: Record<string, string> = {
        granted: "Allowed",
        denied: "Blocked",
        prompt: "Ask",
        unavailable: "Unavailable",
      };
      for (const entry of rows) {
        const line = document.createElement("div");
        line.className = "panel-permission";
        line.append(
          text("span", labels[entry.name] || entry.name),
          text("span", states[entry.state] || "Unavailable"),
        );
        content.append(line);
      }
      break;
    }
  }
  if (model.message) {
    const status = text("p", model.message, "panel-status");
    status.setAttribute("role", "status");
    content.append(status);
  }
  const focused = document.activeElement?.getAttribute("aria-label");
  root.setAttribute("aria-label", titles[model.view]);
  root.replaceChildren(header, content);
  if (changed) close.focus();
  else if (focused) {
    Array.from(root.querySelectorAll<HTMLButtonElement>("button"))
      .find((item) => item.getAttribute("aria-label") === focused)
      ?.focus();
  }
}

window.addEventListener("operon-browser-panel", (event) =>
  render((event as CustomEvent<PanelModel>).detail),
);
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    act("close");
  }
});
window.addEventListener("blur", () => {
  if (token)
    setTimeout(() => {
      if (!document.hasFocus()) act("dismiss");
    }, 75);
});
if (host.__operonBrowserPanel) render(host.__operonBrowserPanel);
