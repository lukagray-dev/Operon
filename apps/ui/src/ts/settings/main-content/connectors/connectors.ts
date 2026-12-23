/**
 * Unified MCP Connectors Settings Panel
 * (`apps/ui/src/ts/settings/main-content/connectors/connectors.ts`).
 *
 * Manages `~/.operon/config/mcp.json` uniformly for any prebuilt `stdio` or
 * `http` MCP server, including optional inbound sender allowlists (`inbound.allowlist`)
 * for event-pushing connectors. Operon ships zero hardcoded channel SDKs.
 */

import { formatRpcErrorMessage } from "../../../shared/authError.js";
import { showConfirmDialog, showPromptDialog } from "../../../shared/dialog.js";
import type {
  HostKind,
  McpConfig,
  McpMarketplaceSource,
  McpServerConfig,
  SettingsBundle,
} from "../../../shared/types.js";
import {
  createSegmentedControl,
  createSettingsCard,
  createSettingsPageHeading,
  createSettingsRow,
  createSettingsSearch,
  createTextField,
  createToggleSwitch,
} from "../../dom.js";
import { pickDirectoryWithFallback } from "../../ipc.js";
import { getCategoryAvailability, settingsState } from "../../state.js";
import {
  catalogConnector,
  catalogPresentation,
  isImportableRemote,
  OFFICIAL_REGISTRY_URL,
  OHUB_MARKETPLACE_SOURCE,
  OHUB_REGISTRY_URL,
  registrySourceLabel,
  renderCatalogSetup,
  renderMcpCatalog,
} from "./browse.js";
import { importConnectorArchive, installCatalogPackage } from "./install.js";
import {
  discoverMcpSkillsIpc,
  installMcpMarketplaceIpc,
  persistMcpConfigIpc,
  signInMcpIpc,
  testMcpConnectionIpc,
  type InstalledMcpConnector,
  type McpCatalogServer,
} from "./ipc.js";
import { showMarketplaceDialog } from "./marketplace.js";
import {
  connectorStatus,
  connectorTitle,
  createConnectorBack,
  createConnectorOverview,
  createConnectorRow,
} from "./overview.js";
import {
  addAllowlistEntry,
  createDefaultMcpServer,
  formatCommandArgs,
  isRetiredMcpEndpoint,
  normalizeConnectorId,
  parseCommandArgs,
} from "./types.js";

let activeConnectorId: string | null = null;
let connectorTab: "browse" | "installed" | null = null;
let marketplaceView = "ohub";
let browseQuery = "";
let installedQuery = "";
let catalogBack: (() => void) | undefined;
const marketplaceKey = (source: McpMarketplaceSource) =>
  JSON.stringify([source.source, source.ref ?? null]);
let disposeCatalog: (() => void) | undefined;
// A successful probe can trigger a Settings refresh while its RPC is still pending.
// Keep the message and in-flight state across that rerender.
const connectorTests = new Map<string, { message: string; pending: boolean }>();

/** Returns whether an individual MCP connector subview is currently open. */
export function isConnectorsSubViewOpen(): boolean {
  return activeConnectorId !== null || catalogBack !== undefined;
}

/** Resets drill-down back to the connectors list when leaving the tab. */
export function resetConnectorsSubView(): void {
  activeConnectorId = null;
  catalogBack = undefined;
  disposeCatalog?.();
  disposeCatalog = undefined;
}

/** Formats a short one-line summary of transport + endpoint/command for list cards. */
function summarizeServer(server: McpServerConfig): string {
  if (server.transport === "skills") {
    if (server.presentation?.description?.trim()) return server.presentation.description;
    const count = server.skills?.length ?? 0;
    return `${count} skill${count === 1 ? "" : "s"}`;
  }
  if (server.transport === "http") {
    if (isRetiredMcpEndpoint(server.url)) return "This Smithery endpoint has been retired.";
    if (server.presentation?.description?.trim()) return server.presentation.description;
    try {
      return new URL(server.url ?? "").host;
    } catch {
      return "HTTP endpoint";
    }
  }
  return server.presentation?.description?.trim() || "Local stdio server";
}

/** Renders an editable key-value map (`env` or `headers`) with secret masking. */
function renderKeyValueEditor(opts: {
  entries: Record<string, string>;
  keyPlaceholder: string;
  emptyLabel: string;
  addButtonLabel: string;
  onChange: (next: Record<string, string>) => void;
}): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "connector-kv-wrap";

  const list = document.createElement("div");
  list.className = "settings-custom-fields-list";

  let mapState = { ...opts.entries };

  const renderRows = () => {
    list.replaceChildren();
    const pairs = Object.entries(mapState);
    if (pairs.length === 0) {
      const hint = document.createElement("div");
      hint.className = "settings-empty-inline";
      hint.textContent = opts.emptyLabel;
      list.appendChild(hint);
      return;
    }

    for (const [k, v] of pairs) {
      const row = document.createElement("div");
      row.className = "settings-kv-row";

      const keyEl = document.createElement("span");
      keyEl.className = "settings-kv-key";
      keyEl.textContent = k;

      const valField = createTextField({
        value: v,
        secret: true,
        mono: true,
        ariaLabel: `Value for ${k}`,
        onInput: (nextVal) => {
          mapState = { ...mapState, [k]: nextVal };
          opts.onChange(mapState);
        },
      });
      valField.wrapper.classList.add("connector-kv-val-wrap");

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "settings-icon-danger-btn";
      delBtn.title = `Remove ${k}`;
      delBtn.setAttribute("aria-label", `Remove ${k}`);
      const delIcon = document.createElement("span");
      delIcon.className = "ui-icon icon-settings-delete";
      delIcon.setAttribute("aria-hidden", "true");
      delBtn.appendChild(delIcon);
      delBtn.addEventListener("click", () => {
        const next = { ...mapState };
        delete next[k];
        mapState = next;
        opts.onChange(mapState);
        renderRows();
      });

      row.appendChild(keyEl);
      row.appendChild(valField.wrapper);
      row.appendChild(delBtn);
      list.appendChild(row);
    }
  };
  renderRows();

  const addBtn = document.createElement("button");
  addBtn.type = "button";
  addBtn.className = "settings-btn-secondary";
  addBtn.textContent = opts.addButtonLabel;
  addBtn.addEventListener("click", () => {
    void showPromptDialog({
      title: opts.addButtonLabel,
      message: "Enter key name:",
      placeholder: opts.keyPlaceholder,
      confirmText: "Add",
      icon: "info",
    }).then((rawKey) => {
      const clean = rawKey?.trim();
      if (!clean || clean in mapState) {
        return;
      }
      mapState = { ...mapState, [clean]: "" };
      opts.onChange(mapState);
      renderRows();
    });
  });

  wrap.appendChild(list);
  wrap.appendChild(addBtn);
  return wrap;
}

function renderConnectorDetailView(opts: {
  container: HTMLElement;
  mcp: McpConfig;
  serverId: string;
  bundle: SettingsBundle;
  host: HostKind;
  onBack: () => void;
  onRerender: () => void;
}): void {
  const { container, mcp, serverId, bundle, host, onBack, onRerender } = opts;
  const server = mcp.servers[serverId];
  if (!server) {
    onBack();
    return;
  }

  const statusBadge = connectorStatus(server.enabled ? "Enabled" : "Disabled", server.enabled);
  const facts: [string, string][] = [
    ["Connector ID", serverId],
    [
      "Transport",
      server.transport === "skills"
        ? "Skills only"
        : server.transport === "http"
          ? "Streamable HTTP"
          : "Local stdio",
    ],
  ];
  if (server.skills?.length) {
    facts.push(["Skills", String(server.skills.length)]);
  }
  const tools = Object.keys(bundle.permissions.mcp_tools.servers[serverId] ?? {})
    .filter((name) => name !== "mode")
    .map((name) => (name.startsWith("mcp:") ? name.slice(4) : name))
    .sort();
  container.append(
    createConnectorBack(onBack),
    createConnectorOverview({
      title: connectorTitle(serverId, server.presentation),
      presentation: server.presentation,
      facts,
      status: [statusBadge],
      tools,
    }),
  );

  const { card, appendDivider } = createSettingsCard(
    "Setup",
    getCategoryAvailability("connectors", host).badgeLabel,
  );

  // Enable Toggle
  card.appendChild(
    createSettingsRow({
      title: "Enable Connector",
      description: "Make this MCP server available in Work sessions on the connected host",
      control: createToggleSwitch({
        checked: server.enabled,
        ariaLabel: `Enable ${serverId}`,
        onChange: (checked) => {
          server.enabled = checked;
          statusBadge.classList.toggle("is-enabled", checked);
          statusBadge.textContent = checked ? "Enabled" : "Disabled";
        },
      }),
    }),
  );

  const isSkillsOnly = server.transport === "skills";
  if (!isSkillsOnly) {
    // Transport Switcher (`stdio` | `http`)
    appendDivider();
    card.appendChild(
      createSettingsRow({
        title: "Transport",
        description: "Local subprocess (`stdio`) or remote/local Streamable HTTP endpoint",
        control: createSegmentedControl<"stdio" | "http">({
          ariaLabel: "MCP transport",
          selectedValue: server.transport === "http" ? "http" : "stdio",
          options: [
            { value: "stdio", label: "stdio" },
            { value: "http", label: "HTTP" },
          ],
          onSelect: (nextTransport) => {
            server.transport = nextTransport;
            onRerender();
          },
        }),
      }),
    );
  }

  if (server.transport === "stdio") {
    appendDivider();
    const cmdField = createTextField({
      value: server.command ?? "",
      placeholder: "npx",
      mono: true,
      ariaLabel: "Command executable",
      onInput: (val) => {
        server.command = val.trim();
      },
    });
    card.appendChild(
      createSettingsRow({
        title: "Command",
        description: "Executable launched for this stdio MCP connector",
        control: cmdField.wrapper,
      }),
    );

    appendDivider();
    const argsField = createTextField({
      value: formatCommandArgs(server.args),
      placeholder: "-y @modelcontextprotocol/server-github",
      mono: true,
      ariaLabel: "Command arguments",
      onInput: (val) => {
        server.args = parseCommandArgs(val);
      },
    });
    card.appendChild(
      createSettingsRow({
        title: "Arguments",
        description: "Space-separated arguments passed to the command",
        control: argsField.wrapper,
      }),
    );

    appendDivider();
    card.appendChild(
      createSettingsRow({
        title: "Environment Variables",
        description: "API tokens and secrets passed to the connector process",
        control: renderKeyValueEditor({
          entries: server.env ?? {},
          keyPlaceholder: "TELEGRAM_BOT_TOKEN",
          emptyLabel: "No environment variables configured.",
          addButtonLabel: "+ Add Variable",
          onChange: (nextEnv) => {
            server.env = nextEnv;
          },
        }),
        alignStart: true,
      }),
    );
  }
  if (server.transport === "http") {
    appendDivider();
    const describeEndpoint = () =>
      isRetiredMcpEndpoint(server.url)
        ? "This Smithery endpoint has been retired. Enter the publisher’s current MCP URL and save."
        : "HTTP / Streamable MCP server URL";
    const urlField = createTextField({
      value: server.url ?? "",
      placeholder: "http://localhost:3333/mcp",
      mono: true,
      ariaLabel: "MCP HTTP URL",
      onInput: (val) => {
        server.url = val.trim();
        const description = endpointRow.querySelector(".settings-row-desc");
        if (description) description.textContent = describeEndpoint();
      },
    });
    const endpointRow = createSettingsRow({
      title: "Endpoint URL",
      description: describeEndpoint(),
      control: urlField.wrapper,
    });
    card.appendChild(endpointRow);

    appendDivider();
    card.appendChild(
      createSettingsRow({
        title: "HTTP Headers",
        description: "Optional Authorization or custom headers",
        control: renderKeyValueEditor({
          entries: server.headers ?? {},
          keyPlaceholder: "Authorization",
          emptyLabel: "No custom headers configured.",
          addButtonLabel: "+ Add Header",
          onChange: (nextHeaders) => {
            server.headers = nextHeaders;
          },
        }),
        alignStart: true,
      }),
    );
  }

  // Optional Inbound Messages Allowlist Section
  if (!isSkillsOnly) {
    appendDivider();
    const inboundEnabled = Boolean(server.inbound?.enabled);
    card.appendChild(
      createSettingsRow({
        title: "Listen for Inbound Messages",
        description:
          "Route incoming connector push events from allowlisted senders into Work sessions",
        control: createToggleSwitch({
          checked: inboundEnabled,
          ariaLabel: `Listen for inbound messages from ${serverId}`,
          onChange: (checked) => {
            server.inbound = {
              enabled: checked,
              allowlist: server.inbound?.allowlist ?? [],
              workspace_dir: server.inbound?.workspace_dir ?? bundle.app.workspace.default_dir,
            };
            onRerender();
          },
        }),
      }),
    );
  }

  if (!isSkillsOnly && server.inbound?.enabled) {
    const inboundCfg = server.inbound;

    appendDivider();
    const wsControl = document.createElement("div");
    wsControl.className = "settings-path-control";
    const wsField = createTextField({
      value: inboundCfg.workspace_dir,
      placeholder: bundle.app.workspace.default_dir || "~/.operon/workspace",
      mono: true,
      ariaLabel: `${serverId} inbound workspace directory`,
      onInput: (val) => {
        inboundCfg.workspace_dir = val.trim();
      },
    });
    const browseBtn = document.createElement("button");
    browseBtn.type = "button";
    browseBtn.className = "settings-browse-icon-btn";
    browseBtn.title = "Browse workspace folder";
    browseBtn.setAttribute("aria-label", "Browse workspace folder");
    const browseIcon = document.createElement("span");
    browseIcon.className = "ui-icon icon-perm-directory";
    browseIcon.setAttribute("aria-hidden", "true");
    browseBtn.appendChild(browseIcon);
    browseBtn.addEventListener("click", () => {
      void pickDirectoryWithFallback({
        title: "Select Connector Workspace Directory",
        defaultPath: inboundCfg.workspace_dir || bundle.app.workspace.default_dir,
      }).then((picked) => {
        if (!picked) return;
        wsField.input.value = picked;
        inboundCfg.workspace_dir = picked;
      });
    });
    wsControl.appendChild(wsField.wrapper);
    wsControl.appendChild(browseBtn);

    card.appendChild(
      createSettingsRow({
        title: "Inbound Workspace Directory",
        description: "Default working folder for sessions created by inbound messages",
        control: wsControl,
      }),
    );

    appendDivider();
    const allowWrap = document.createElement("div");
    allowWrap.className = "connector-allowlist-wrap";

    const addRow = document.createElement("div");
    addRow.className = "connector-allowlist-input-row";
    const allowInput = document.createElement("input");
    allowInput.type = "text";
    allowInput.className = "settings-input is-mono";
    allowInput.placeholder = "e.g. +919876543210 or 123456789";
    allowInput.autocomplete = "off";
    allowInput.spellcheck = false;

    const addBtn = document.createElement("button");
    addBtn.type = "button";
    addBtn.className = "settings-btn-secondary";
    addBtn.textContent = "Add";

    const chipsBox = document.createElement("div");
    chipsBox.className = "connector-allowlist-box";

    const renderAllowlistChips = () => {
      chipsBox.replaceChildren();
      if (inboundCfg.allowlist.length === 0) {
        const empty = document.createElement("div");
        empty.className = "settings-empty-inline";
        empty.textContent = "No senders allowlisted (all inbound messages are dropped).";
        chipsBox.appendChild(empty);
        return;
      }

      for (const idVal of inboundCfg.allowlist) {
        const chip = document.createElement("span");
        chip.className = "connector-allowlist-chip";

        const txt = document.createElement("span");
        txt.textContent = idVal;

        const rmBtn = document.createElement("button");
        rmBtn.type = "button";
        rmBtn.className = "connector-allowlist-remove";
        rmBtn.title = `Remove ${idVal}`;
        rmBtn.setAttribute("aria-label", `Remove ${idVal}`);
        const rmIcon = document.createElement("span");
        rmIcon.className = "ui-icon icon-settings-close";
        rmIcon.setAttribute("aria-hidden", "true");
        rmBtn.appendChild(rmIcon);
        rmBtn.addEventListener("click", () => {
          inboundCfg.allowlist = inboundCfg.allowlist.filter((entry) => entry !== idVal);
          renderAllowlistChips();
        });

        chip.appendChild(txt);
        chip.appendChild(rmBtn);
        chipsBox.appendChild(chip);
      }
    };
    renderAllowlistChips();

    const handleAddAllowlist = () => {
      const next = addAllowlistEntry(inboundCfg.allowlist, allowInput.value);
      if (next !== inboundCfg.allowlist) {
        inboundCfg.allowlist = next;
        allowInput.value = "";
        renderAllowlistChips();
      }
    };

    addBtn.addEventListener("click", handleAddAllowlist);
    allowInput.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Enter") {
        event.preventDefault();
        handleAddAllowlist();
      }
    });

    addRow.appendChild(allowInput);
    addRow.appendChild(addBtn);
    allowWrap.appendChild(addRow);
    allowWrap.appendChild(chipsBox);

    card.appendChild(
      createSettingsRow({
        title: "Sender Allowlist",
        description:
          "Only verified sender IDs in this list can trigger sessions; unlisted senders are dropped.",
        control: allowWrap,
        alignStart: true,
      }),
    );
  }

  const statusMsg = document.createElement("div");
  statusMsg.className = "settings-status-note";
  statusMsg.dataset.mcpTestStatus = serverId;
  statusMsg.setAttribute("role", "status");
  statusMsg.textContent = connectorTests.get(serverId)?.message ?? "";
  card.appendChild(statusMsg);

  appendDivider();
  const actionsRow = document.createElement("div");
  actionsRow.className = "settings-form-actions";

  const deleteBtn = document.createElement("button");
  deleteBtn.type = "button";
  deleteBtn.className = "settings-btn-danger-outline";
  deleteBtn.textContent = "Delete Connector";
  deleteBtn.addEventListener("click", () => {
    void showConfirmDialog({
      title: "Delete Connector",
      message: `Remove "${serverId}" from config/mcp.json?`,
      confirmText: "Delete",
      cancelText: "Cancel",
      isDanger: true,
      icon: "trash",
    }).then(async (confirmed) => {
      if (!confirmed) return;
      connectorTests.delete(serverId);
      delete mcp.servers[serverId];
      const res = await persistMcpConfigIpc(mcp);
      const current = settingsState.getBundle();
      if (current) {
        settingsState.setBundle({ ...current, mcp: res.mcp });
      }
      onBack();
    });
  });

  const testBtn = document.createElement("button");
  testBtn.type = "button";
  testBtn.className = "settings-btn-secondary";
  testBtn.textContent = "Test Connection";
  testBtn.dataset.mcpTestButton = serverId;
  const retiredEndpoint = server.transport === "http" && isRetiredMcpEndpoint(server.url);
  testBtn.disabled = retiredEndpoint || (connectorTests.get(serverId)?.pending ?? false);
  const signInBtn = document.createElement("button");
  signInBtn.type = "button";
  signInBtn.className = "settings-btn-secondary";
  signInBtn.textContent = "Sign in";
  signInBtn.dataset.mcpSignInButton = serverId;
  signInBtn.disabled = testBtn.disabled;

  const runConnectionAction = async (signIn: boolean) => {
    if (connectorTests.get(serverId)?.pending) return;
    const saved = settingsState.getBundle()?.mcp.servers[serverId];
    if (JSON.stringify(saved) !== JSON.stringify(server)) {
      statusMsg.textContent = "Save Connector before testing or signing in.";
      return;
    }
    const updateStatus = (message: string, pending: boolean) => {
      connectorTests.set(serverId, { message, pending });
      // Find the current elements in case the config watcher replaced the panel.
      const key = CSS.escape(serverId);
      const note = container.querySelector<HTMLElement>(`[data-mcp-test-status="${key}"]`);
      const button = container.querySelector<HTMLButtonElement>(`[data-mcp-test-button="${key}"]`);
      const signInButton = container.querySelector<HTMLButtonElement>(
        `[data-mcp-sign-in-button="${key}"]`,
      );
      if (note) note.textContent = message;
      if (button) button.disabled = pending;
      if (signInButton) signInButton.disabled = pending;
    };
    let authorized = false;
    try {
      if (signIn) {
        updateStatus("Waiting for sign-in in your browser…", true);
        await signInMcpIpc(serverId);
        authorized = true;
      }
      updateStatus(`Probing ${serverId}…`, true);
      const res = await testMcpConnectionIpc(serverId);
      updateStatus(authorized && !res.ok ? `Signed in. ${res.message}` : res.message, false);
      const current = settingsState.getBundle();
      if (current && res.permissions) {
        settingsState.setBundle({ ...current, permissions: res.permissions });
      }
    } catch (err) {
      const label = authorized
        ? "Signed in. Test failed"
        : signIn
          ? "Sign-in failed"
          : "Test failed";
      updateStatus(`${label}: ${formatRpcErrorMessage(err)}`, false);
    }
  };
  testBtn.onclick = () => {
    void runConnectionAction(false);
  };
  signInBtn.onclick = () => {
    void runConnectionAction(true);
  };

  const saveBtn = document.createElement("button");
  saveBtn.type = "button";
  saveBtn.className = "settings-btn-primary";
  saveBtn.textContent = "Save Connector";
  saveBtn.addEventListener("click", () => {
    void persistMcpConfigIpc(mcp)
      .then((res) => {
        if (!connectorTests.get(serverId)?.pending) connectorTests.delete(serverId);
        const current = settingsState.getBundle();
        if (current) {
          settingsState.setBundle({ ...current, mcp: res.mcp });
        }
        statusMsg.textContent = `${serverId} configuration saved.`;
      })
      .catch((err) => {
        statusMsg.textContent = `Save failed: ${err instanceof Error ? err.message : String(err)}`;
      });
  });

  actionsRow.appendChild(deleteBtn);
  if (!isSkillsOnly) {
    actionsRow.appendChild(testBtn);
  }
  if (host !== "mobile" && server.transport === "http" && server.url?.startsWith("https://")) {
    actionsRow.appendChild(signInBtn);
    const checkSkillsBtn = document.createElement("button");
    checkSkillsBtn.type = "button";
    checkSkillsBtn.className = "settings-btn-secondary";
    checkSkillsBtn.textContent = "Check Skills";
    checkSkillsBtn.onclick = () => {
      checkSkillsBtn.disabled = true;
      checkSkillsBtn.textContent = "Checking…";
      void discoverMcpSkillsIpc(serverId)
        .then((res) => {
          const current = settingsState.getBundle();
          if (current) {
            settingsState.setBundle({ ...current, mcp: res.mcp });
          }
          statusMsg.textContent =
            res.count > 0
              ? `Found ${res.count} skill${res.count === 1 ? "" : "s"}.`
              : "No skills published by this connector.";
          onRerender();
        })
        .catch((err) => {
          statusMsg.textContent = `Skill check failed: ${formatRpcErrorMessage(err)}`;
        })
        .finally(() => {
          checkSkillsBtn.disabled = false;
          checkSkillsBtn.textContent = "Check Skills";
        });
    };
    actionsRow.appendChild(checkSkillsBtn);
  }
  actionsRow.appendChild(saveBtn);
  card.appendChild(actionsRow);

  container.appendChild(card);

  if (server.skills?.length) {
    const skillsCard = createSettingsCard(
      "Skills",
      `${server.skills.filter((skill) => skill.enabled).length} of ${server.skills.length} enabled`,
    );
    server.skills.forEach((skill, idx) => {
      if (idx > 0) skillsCard.appendDivider();
      skillsCard.card.appendChild(
        createSettingsRow({
          title: skill.name,
          description: `${skill.description} — ${skill.path}`,
          control: createToggleSwitch({
            checked: skill.enabled,
            ariaLabel: `Enable skill ${skill.name}`,
            onChange: (checked) => {
              skill.enabled = checked;
            },
          }),
        }),
      );
    });
    const skillsActions = document.createElement("div");
    skillsActions.className = "settings-form-actions";
    const saveSkillsBtn = document.createElement("button");
    saveSkillsBtn.type = "button";
    saveSkillsBtn.className = "settings-btn-primary";
    saveSkillsBtn.textContent = "Save Skills";
    saveSkillsBtn.addEventListener("click", () => {
      void persistMcpConfigIpc(mcp)
        .then((res) => {
          const current = settingsState.getBundle();
          if (current) {
            settingsState.setBundle({ ...current, mcp: res.mcp });
          }
          statusMsg.textContent = `${serverId} skills saved.`;
        })
        .catch((err) => {
          statusMsg.textContent = `Save failed: ${err instanceof Error ? err.message : String(err)}`;
        });
    });
    skillsActions.appendChild(saveSkillsBtn);
    skillsCard.appendDivider();
    skillsCard.card.appendChild(skillsActions);
    container.appendChild(skillsCard.card);
  }
}

/** Renders the Unified MCP Connectors list or detail editor into `container`. */
export function renderConnectorsPanel(
  container: HTMLElement,
  bundle: SettingsBundle,
  host: HostKind,
): void {
  disposeCatalog?.();
  disposeCatalog = undefined;
  catalogBack = undefined;
  container.replaceChildren();

  const mcp: McpConfig = structuredClone(bundle.mcp);

  if (host === "mobile") {
    const { card: noticeCard } = createSettingsCard();
    const note = document.createElement("div");
    note.className = "settings-info-banner";
    note.textContent =
      "MCP connectors run on the computer hosting the Work session. This page shows your synced connector settings.";
    noticeCard.appendChild(note);
    container.appendChild(noticeCard);
  }

  if (activeConnectorId !== null && mcp.servers[activeConnectorId]) {
    const detail = document.createElement("section");
    detail.className = "connectors-directory-page";
    container.append(detail);
    renderConnectorDetailView({
      container: detail,
      mcp,
      serverId: activeConnectorId,
      bundle,
      host,
      onBack: () => {
        activeConnectorId = null;
        renderConnectorsPanel(container, settingsState.getBundle() ?? bundle, host);
        container.querySelector<HTMLButtonElement>(".settings-directory-row")?.focus();
      },
      onRerender: () => {
        renderConnectorsPanel(container, { ...bundle, mcp }, host);
      },
    });
    return;
  }

  const page = document.createElement("section");
  page.className = "connectors-directory-page";
  page.append(createSettingsPageHeading("Connectors"));
  container.append(page);
  const toolbar = document.createElement("div");
  toolbar.className = "connectors-toolbar";
  const tab = connectorTab ?? (Object.keys(mcp.servers).length ? "installed" : "browse");
  const sources = (mcp.marketplaces ?? []).filter(
    (source) => host !== "mobile" || source.kind === "registry",
  );
  const selectedSource = sources.find((source) => marketplaceKey(source) === marketplaceView);
  const selectedGit =
    selectedSource && selectedSource.kind !== "registry" ? selectedSource : undefined;
  const activeRegistryUrl = selectedGit
    ? undefined
    : selectedSource?.kind === "registry"
      ? selectedSource.source
      : marketplaceView === "official"
        ? OFFICIAL_REGISTRY_URL
        : OHUB_REGISTRY_URL;
  const activeSourceLabel = selectedGit ? undefined : registrySourceLabel(activeRegistryUrl);
  toolbar.append(
    createSegmentedControl<"browse" | "installed">({
      options: [
        { value: "browse", label: "Browse" },
        { value: "installed", label: "Installed" },
      ],
      selectedValue: tab,
      ariaLabel: "Connector views",
      onSelect: (selection) => {
        connectorTab = selection;
        renderConnectorsPanel(container, settingsState.getBundle() ?? bundle, host);
        container.querySelector<HTMLElement>(".settings-segmented-btn.is-active")?.focus();
      },
    }),
  );

  const searchLabel =
    tab === "installed"
      ? "Search installed"
      : selectedGit
        ? "Search marketplace"
        : "Search connectors";
  const { wrapper: searchWrap, input: search } = createSettingsSearch(
    searchLabel,
    tab === "browse" ? browseQuery : installedQuery,
  );
  search.classList.add("connector-catalog-search");
  search.maxLength = 128;
  search.addEventListener("input", () => {
    if (tab === "browse") browseQuery = search.value;
    else installedQuery = search.value;
  });
  toolbar.append(searchWrap);

  const addMenu = document.createElement("details");
  addMenu.className = "connectors-add-menu";
  const addBtn = document.createElement("summary");
  addBtn.id = "btn-add-connector";
  addBtn.className = "settings-btn-primary";
  const chevron = document.createElement("span");
  chevron.className = "ui-icon icon-settings-chevron-right";
  chevron.setAttribute("aria-hidden", "true");
  addBtn.append("Add", chevron);
  const actions = document.createElement("div");
  actions.className = "connectors-add-actions";

  const marketplace = document.createElement("button");
  marketplace.type = "button";
  marketplace.textContent = "Add a marketplace";
  marketplace.onclick = () => {
    addMenu.open = false;
    addBtn.focus();
    showMarketplaceDialog(async (source) => {
      const current = settingsState.getBundle() ?? bundle;
      const sources = current.mcp.marketplaces ?? [];
      if (sources.some((entry) => entry.source === source.source && entry.ref === source.ref)) {
        throw new Error("This marketplace source is already added.");
      }
      const result = await persistMcpConfigIpc({
        ...current.mcp,
        marketplaces: [...sources, source],
      });
      connectorTab = "browse";
      browseQuery = "";
      if (host !== "mobile" || source.kind === "registry") {
        marketplaceView = marketplaceKey(source);
      }
      settingsState.setBundle({ ...(settingsState.getBundle() ?? current), mcp: result.mcp });
    });
  };

  const archive = document.createElement("button");
  archive.type = "button";
  archive.textContent = "Connect archive";
  const canInstall = host === "desktop";
  archive.disabled = !canInstall;
  if (!canInstall) archive.title = "Import from the desktop host running Work.";
  const archivePicker = document.createElement("input");
  archivePicker.type = "file";
  archivePicker.accept = ".mcpb,.dxt,.zip";
  archivePicker.hidden = true;
  function showInstalled(result: InstalledMcpConnector, origin: HTMLElement = page): void {
    const stillOnConnectors = origin.isConnected && settingsState.getActiveTab() === "connectors";
    if (stillOnConnectors) {
      activeConnectorId = result.id;
      connectorTab = "installed";
    }
    const next = { ...(settingsState.getBundle() ?? bundle), mcp: result.mcp };
    settingsState.setBundle(next);
    if (stillOnConnectors) {
      renderConnectorsPanel(container, next, host);
      container.querySelector<HTMLButtonElement>(".connector-back")?.focus();
    }
  }
  archive.onclick = () => {
    addMenu.open = false;
    addBtn.focus();
    archivePicker.click();
  };
  archivePicker.onchange = async () => {
    const file = archivePicker.files?.[0];
    archivePicker.value = "";
    if (!file) return;
    archive.disabled = true;
    addBtn.setAttribute("aria-busy", "true");
    const originalLabel = addBtn.firstChild;
    if (originalLabel) originalLabel.textContent = "Importing…";
    try {
      const result = await importConnectorArchive(file);
      if (result) showInstalled(result);
    } catch (error) {
      await showConfirmDialog({
        title: "Couldn’t import archive",
        message:
          error instanceof Error ? error.message : "Choose a valid MCP bundle and try again.",
        confirmText: "Close",
        hideCancel: true,
      });
    } finally {
      archive.disabled = false;
      addBtn.removeAttribute("aria-busy");
      if (originalLabel) originalLabel.textContent = "Add";
    }
  };
  const custom = document.createElement("button");
  custom.type = "button";
  custom.textContent = "Add custom MCP";
  custom.onclick = () => {
    addMenu.open = false;
    addBtn.focus();
    void showPromptDialog({
      title: "Add MCP Connector",
      message: "Enter a unique identifier for this MCP connector (e.g. mcp_telegram, mcp_slack):",
      placeholder: "mcp_custom",
      confirmText: "Create",
      icon: "info",
    }).then(async (raw) => {
      if (!raw) return;
      const serverId = normalizeConnectorId(raw);
      if (!serverId) return;
      const latest = structuredClone(settingsState.getBundle()?.mcp ?? mcp);
      if (!latest.servers[serverId]) {
        latest.servers[serverId] = createDefaultMcpServer("stdio");
        const res = await persistMcpConfigIpc(latest);
        const current = settingsState.getBundle();
        if (current) {
          settingsState.setBundle({ ...current, mcp: res.mcp });
        }
      }
      connectorTab = "installed";
      activeConnectorId = serverId;
      renderConnectorsPanel(container, settingsState.getBundle() ?? { ...bundle, mcp }, host);
    });
  };
  actions.append(marketplace, archive, custom);
  addMenu.append(addBtn, actions);
  // Close when focus leaves the menu or Escape returns focus to its trigger.
  addMenu.addEventListener("focusout", (event) => {
    if (!addMenu.contains(event.relatedTarget as Node | null)) addMenu.open = false;
  });
  addMenu.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !addMenu.open) return;
    event.stopPropagation();
    addMenu.open = false;
    addBtn.focus();
  });
  toolbar.append(addMenu, archivePicker);
  page.appendChild(toolbar);

  if (tab === "browse") {
    const sourcePicker = document.createElement("select");
    sourcePicker.className = "settings-input connector-source-picker";
    sourcePicker.setAttribute("aria-label", "Marketplace source");
    sourcePicker.add(new Option("O-Hub", "ohub"));
    sourcePicker.add(new Option("Official MCP Registry", "official"));
    for (const source of sources) {
      const title = source.ref
        ? `${source.source} (${source.ref})`
        : source.kind === "registry"
          ? `${registrySourceLabel(source.source)} (${source.source})`
          : source.source;
      sourcePicker.add(new Option(title, marketplaceKey(source)));
    }
    sourcePicker.value = selectedSource
      ? marketplaceView
      : marketplaceView === "official"
        ? "official"
        : "ohub";
    sourcePicker.onchange = () => {
      marketplaceView = sourcePicker.value;
      browseQuery = "";
      renderConnectorsPanel(container, settingsState.getBundle() ?? bundle, host);
      container.querySelector<HTMLSelectElement>('[aria-label="Marketplace source"]')?.focus();
    };
    page.append(sourcePicker);

    disposeCatalog = renderMcpCatalog(
      page,
      search,
      mcp,
      (listing, trigger) => {
        const scrollHost = container.closest<HTMLElement>(".settings-content-viewport");
        const previousScroll = scrollHost?.scrollTop ?? 0;
        const detail = document.createElement("section");
        detail.className = "connectors-directory-page";
        const goBack = () => {
          catalogBack = undefined;
          detail.remove();
          page.hidden = false;
          if (scrollHost) scrollHost.scrollTop = previousScroll;
          trigger.focus({ preventScroll: true });
        };
        catalogBack = goBack;
        page.hidden = true;
        container.append(detail);

        let resolvedGitUrl = listing.external_git;

        const detailMarketplace =
          selectedGit ??
          (host !== "mobile" && activeRegistryUrl === OHUB_REGISTRY_URL && listing.external_git
            ? OHUB_MARKETPLACE_SOURCE
            : undefined);

        function showDetails(entry: McpCatalogServer): void {
          if (entry.external_git) resolvedGitUrl = entry.external_git;
          const presentation = catalogPresentation(entry, activeSourceLabel);
          const facts: [string, string][] = [["Listing", entry.name]];
          const choices = [
            entry.remotes.some(isImportableRemote) ? "Streamable HTTP" : "",
            entry.packages.length ? "Local package" : "",
            entry.skills?.length ? `${entry.skills.length} skill${entry.skills.length === 1 ? "" : "s"}` : "",
          ].filter(Boolean);
          if (choices.length) facts.push(["Connection options", choices.join(" · ")]);
          detail.replaceChildren(
            createConnectorBack(goBack),
            createConnectorOverview({
              title: presentation.title ?? entry.name,
              presentation,
              facts,
            }),
            renderCatalogSetup(
              entry,
              settingsState.getBundle()?.mcp ?? mcp,
              async (item, remote) => {
                const current = settingsState.getBundle() ?? bundle;
                const { id, config } = catalogConnector(
                  current.mcp,
                  item,
                  remote,
                  activeSourceLabel,
                );
                let nextMcp = current.mcp;
                if (config) {
                  const updated = await persistMcpConfigIpc({
                    ...current.mcp,
                    servers: { ...current.mcp.servers, [id]: config },
                  });
                  nextMcp = updated.mcp;
                  if (host !== "mobile" && remote.url.startsWith("https://")) {
                    try {
                      const skillRes = await discoverMcpSkillsIpc(id);
                      nextMcp = skillRes.mcp;
                    } catch {
                      // Best-effort discovery; connector itself is already saved.
                    }
                  }
                }
                showInstalled({ id, mcp: nextMcp }, detail);
              },
              detailMarketplace,
              canInstall
                ? async (item, pkg) => {
                    const result = await installCatalogPackage(item, pkg, activeRegistryUrl);
                    if (result) showInstalled(result, detail);
                  }
                : undefined,
              showDetails,
              canInstall && detailMarketplace
                ? async (item) => {
                    const result = await installMcpMarketplaceIpc(
                      detailMarketplace,
                      item.name,
                      resolvedGitUrl,
                    );
                    showInstalled(result, detail);
                  }
                : undefined,
            ),
          );
          if (scrollHost) scrollHost.scrollTop = 0;
          detail
            .querySelector<HTMLButtonElement>(".connector-back")
            ?.focus({ preventScroll: true });
        }

        showDetails(listing);
      },
      selectedGit,
      activeRegistryUrl,
    );
    return;
  }

  const listWrap = document.createElement("div");
  listWrap.className = "settings-directory";
  const empty = document.createElement("p");
  empty.className = "settings-empty-inline settings-directory-empty";
  empty.setAttribute("role", "status");
  const entries = Object.entries(mcp.servers);

  function renderInstalled(): void {
    const query = search.value.trim().toLowerCase();
    const matches = entries.filter(([id, cfg]) =>
      [id, connectorTitle(id, cfg.presentation), summarizeServer(cfg)].some((value) =>
        value.toLowerCase().includes(query),
      ),
    );
    listWrap.replaceChildren(
      ...matches.map(([id, cfg]) => {
        const statuses = [connectorStatus(cfg.enabled ? "Enabled" : "Disabled", cfg.enabled)];
        if (cfg.inbound?.enabled) statuses.push(connectorStatus("Inbound"));
        return createConnectorRow(
          connectorTitle(id, cfg.presentation),
          summarizeServer(cfg),
          () => {
            activeConnectorId = id;
            renderConnectorsPanel(container, settingsState.getBundle() ?? bundle, host);
            container.querySelector<HTMLButtonElement>(".connector-back")?.focus();
          },
          statuses,
          cfg.presentation?.icon,
        );
      }),
    );
    empty.hidden = matches.length > 0;
    empty.textContent = entries.length ? "No matching connectors." : "No connectors installed.";
  }

  search.disabled = entries.length === 0;
  search.oninput = renderInstalled;
  page.append(listWrap, empty);
  renderInstalled();
}
