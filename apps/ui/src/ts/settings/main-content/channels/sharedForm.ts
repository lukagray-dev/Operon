/**
 * Shared XSS-safe DOM builders for all 5 channel configuration views
 * (`whatsapp`, `telegram`, `discord`, `slack`, `feishu`).
 */

import type { ChannelConnectorConfig, ChannelsConfig, HostKind } from "../../../shared/types.js";
import {
  createSettingsCard,
  createSettingsRow,
  createTextField,
  createToggleSwitch,
} from "../../dom.js";
import { settingsState } from "../../state.js";
import { persistChannelsConfigIpc, testChannelConnectionIpc } from "./ipc.js";
import type { ChannelDescriptor } from "./types.js";

export interface ChannelDetailExtraRow {
  title: string;
  description: string;
  control: HTMLElement;
  alignStart?: boolean;
}

/**
 * Normalizes and appends an identifier into `allowlist` without duplicates.
 * Exported as a pure helper for unit testing.
 */
export function addOwnerAllowlistEntry(allowlist: string[], rawEntry: string): string[] {
  const clean = rawEntry.trim();
  if (!clean || allowlist.includes(clean)) {
    return allowlist;
  }
  return [...allowlist, clean];
}

/** Builds a standardized detail view for any of the 5 uniform connectors. */
export function renderStandardChannelDetailView(opts: {
  container: HTMLElement;
  channels: ChannelsConfig;
  descriptor: ChannelDescriptor;
  host: HostKind;
  extraRows: ChannelDetailExtraRow[];
  extraActionButtons?: HTMLElement[];
  onBack: () => void;
  onRerender: () => void;
}): void {
  const {
    container,
    channels,
    descriptor,
    host,
    extraRows,
    extraActionButtons = [],
    onBack,
  } = opts;
  const connector: ChannelConnectorConfig = channels[descriptor.id];

  // Top Back + Status bar
  const navBar = document.createElement("div");
  navBar.className = "settings-subview-nav";

  const backBtn = document.createElement("button");
  backBtn.type = "button";
  backBtn.className = "settings-back-btn";
  const backIcon = document.createElement("span");
  backIcon.className = "ui-icon icon-settings-chevron-left";
  backIcon.setAttribute("aria-hidden", "true");
  const backLabel = document.createElement("span");
  backLabel.textContent = "Back";
  backBtn.appendChild(backIcon);
  backBtn.appendChild(backLabel);
  backBtn.addEventListener("click", onBack);

  const titleWrap = document.createElement("div");
  titleWrap.className = "settings-subview-title-wrap";
  const icon = document.createElement("span");
  icon.className = `channel-icon ${descriptor.iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  const titleEl = document.createElement("span");
  titleEl.className = "settings-subview-title";
  titleEl.textContent = `${descriptor.label} Configuration`;
  titleWrap.appendChild(icon);
  titleWrap.appendChild(titleEl);

  const statusBadge = document.createElement("span");
  statusBadge.className = `channel-status-badge ${connector.enabled ? "is-enabled" : ""}`;
  statusBadge.textContent = connector.enabled ? "Enabled" : "Disabled";

  navBar.appendChild(backBtn);
  navBar.appendChild(titleWrap);
  navBar.appendChild(statusBadge);
  container.appendChild(navBar);

  const { card, appendDivider } = createSettingsCard(
    `${descriptor.label} Settings`,
    host !== "desktop" ? "Desktop only" : null,
  );

  // Enable Toggle
  card.appendChild(
    createSettingsRow({
      title: `Enable ${descriptor.label} Bridge`,
      description: `Listen for incoming ${descriptor.label} messages in Operon Work mode`,
      control: createToggleSwitch({
        checked: connector.enabled,
        ariaLabel: `Enable ${descriptor.label} bridge`,
        onChange: (checked) => {
          connector.enabled = checked;
          statusBadge.classList.toggle("is-enabled", checked);
          statusBadge.textContent = checked ? "Enabled" : "Disabled";
        },
      }),
    }),
  );

  // Channel-specific credential & routing rows
  for (const row of extraRows) {
    appendDivider();
    card.appendChild(createSettingsRow(row));
  }

  // Shared Workspace Directory Row
  appendDivider();
  const wsField = createTextField({
    value: connector.workspace_dir,
    placeholder: "~/.operon/workspace",
    mono: true,
    ariaLabel: `${descriptor.label} workspace directory`,
    onInput: (val) => {
      connector.workspace_dir = val.trim();
    },
  });
  card.appendChild(
    createSettingsRow({
      title: "Workspace Directory",
      description: `Default working directory for ${descriptor.label} Owner sessions`,
      control: wsField.wrapper,
    }),
  );

  // Shared Owner Allowlist Chip Manager
  appendDivider();
  const allowWrap = document.createElement("div");
  allowWrap.className = "channel-allowlist-wrap";

  const addRow = document.createElement("div");
  addRow.className = "channel-allowlist-input-row";
  const allowInput = document.createElement("input");
  allowInput.type = "text";
  allowInput.className = "settings-input is-mono";
  allowInput.placeholder = descriptor.allowlistPlaceholder;
  allowInput.autocomplete = "off";
  allowInput.spellcheck = false;

  const addBtn = document.createElement("button");
  addBtn.type = "button";
  addBtn.className = "settings-btn-secondary";
  addBtn.textContent = "Add";

  const chipsBox = document.createElement("div");
  chipsBox.className = "channel-allowlist-box";

  const renderAllowlistChips = () => {
    chipsBox.replaceChildren();
    if (connector.owner_allowlist.length === 0) {
      const empty = document.createElement("div");
      empty.className = "settings-empty-inline";
      empty.textContent = "No Owner senders allowlisted (all senders run as Guest).";
      chipsBox.appendChild(empty);
      return;
    }

    for (const idVal of connector.owner_allowlist) {
      const chip = document.createElement("span");
      chip.className = "channel-allowlist-chip";

      const txt = document.createElement("span");
      txt.textContent = idVal;

      const rmBtn = document.createElement("button");
      rmBtn.type = "button";
      rmBtn.className = "channel-allowlist-remove";
      rmBtn.title = `Remove ${idVal}`;
      rmBtn.setAttribute("aria-label", `Remove ${idVal}`);
      const rmIcon = document.createElement("span");
      rmIcon.className = "ui-icon icon-settings-close";
      rmIcon.setAttribute("aria-hidden", "true");
      rmBtn.appendChild(rmIcon);
      rmBtn.addEventListener("click", () => {
        connector.owner_allowlist = connector.owner_allowlist.filter((entry) => entry !== idVal);
        renderAllowlistChips();
      });

      chip.appendChild(txt);
      chip.appendChild(rmBtn);
      chipsBox.appendChild(chip);
    }
  };
  renderAllowlistChips();

  const handleAddAllowlist = () => {
    const next = addOwnerAllowlistEntry(connector.owner_allowlist, allowInput.value);
    if (next !== connector.owner_allowlist) {
      connector.owner_allowlist = next;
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
      title: "Owner Sender Allowlist",
      description: descriptor.allowlistHint,
      control: allowWrap,
      alignStart: true,
    }),
  );

  const statusMsg = document.createElement("div");
  statusMsg.className = "settings-status-note";
  card.appendChild(statusMsg);

  appendDivider();
  const actionsRow = document.createElement("div");
  actionsRow.className = "settings-form-actions";

  for (const extraBtn of extraActionButtons) {
    actionsRow.appendChild(extraBtn);
  }

  const testBtn = document.createElement("button");
  testBtn.type = "button";
  testBtn.className = "settings-btn-secondary";
  testBtn.textContent = "Test Connection";
  testBtn.addEventListener("click", () => {
    statusMsg.textContent = `Testing ${descriptor.label} connection...`;
    void testChannelConnectionIpc(descriptor.id)
      .then((res) => {
        statusMsg.textContent = res.message;
      })
      .catch((err) => {
        statusMsg.textContent = `Test failed: ${err instanceof Error ? err.message : String(err)}`;
      });
  });

  const saveBtn = document.createElement("button");
  saveBtn.type = "button";
  saveBtn.className = "settings-btn-primary";
  saveBtn.textContent = "Save Connector";
  saveBtn.addEventListener("click", () => {
    void persistChannelsConfigIpc(channels)
      .then((res) => {
        const current = settingsState.getBundle();
        if (current) {
          settingsState.setBundle({ ...current, channels: res.channels });
        }
        statusMsg.textContent = `${descriptor.label} connector configuration saved.`;
      })
      .catch((err) => {
        statusMsg.textContent = `Save failed: ${err instanceof Error ? err.message : String(err)}`;
      });
  });

  actionsRow.appendChild(testBtn);
  actionsRow.appendChild(saveBtn);
  card.appendChild(actionsRow);

  container.appendChild(card);
}
