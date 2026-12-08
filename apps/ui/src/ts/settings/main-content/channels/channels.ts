/**
 * Channels Settings Coordinator (`apps/ui/src/ts/settings/main-content/channels/channels.ts`).
 *
 * Treats all 5 connectors (`whatsapp`, `telegram`, `discord`, `slack`, `feishu`)
 * uniformly and surfaces a `"Desktop only"` badge + info notice on non-desktop hosts.
 */

import type { ChannelId, ChannelsConfig, HostKind, SettingsBundle } from "../../../shared/types.js";
import { createSettingsCard, createSettingsHeaderBanner } from "../../dom.js";
import { settingsState } from "../../state.js";
import { renderDiscordChannel } from "./discord/discord.js";
import { renderFeishuChannel } from "./feishu/feishu.js";
import { renderSlackChannel } from "./slack/slack.js";
import { renderTelegramChannel } from "./telegram/telegram.js";
import { CHANNEL_DESCRIPTORS } from "./types.js";
import { renderWhatsAppChannel } from "./whatsapp/whatsapp.js";

let activeChannelId: ChannelId | null = null;

/** Resets drill-down back to the uniform 5-channel list when leaving the tab. */
export function resetChannelsSubView(): void {
  activeChannelId = null;
}

/** Renders the Channels list or active channel detail view into `container`. */
export function renderChannelsPanel(
  container: HTMLElement,
  bundle: SettingsBundle,
  host: HostKind,
): void {
  container.replaceChildren();

  const channels: ChannelsConfig = structuredClone(bundle.channels);
  const badgeText = host !== "desktop" ? "Desktop only" : null;

  container.appendChild(
    createSettingsHeaderBanner({
      iconClass: "icon-settings-channels",
      title: "Connectors",
      description:
        "Configure WhatsApp, Telegram, Discord, Slack, and Feishu / Lark connectors and Owner allowlists.",
      badgeText,
    }),
  );

  if (host !== "desktop") {
    const { card: noticeCard } = createSettingsCard();
    const note = document.createElement("div");
    note.className = "settings-info-banner";
    note.textContent =
      "Connector bridges execute locally inside the Operon Desktop daemon. You can inspect or edit synced connector config here; enablement runs on Desktop.";
    noticeCard.appendChild(note);
    container.appendChild(noticeCard);
  }

  if (activeChannelId !== null) {
    const desc = CHANNEL_DESCRIPTORS.find((d) => d.id === activeChannelId);
    if (desc) {
      const common = {
        container,
        channels,
        descriptor: desc,
        host,
        onBack: () => {
          activeChannelId = null;
          renderChannelsPanel(container, settingsState.getBundle() ?? bundle, host);
        },
        onRerender: () => {
          renderChannelsPanel(container, settingsState.getBundle() ?? bundle, host);
        },
      };
      switch (activeChannelId) {
        case "whatsapp":
          renderWhatsAppChannel(common);
          return;
        case "telegram":
          renderTelegramChannel(common);
          return;
        case "discord":
          renderDiscordChannel(common);
          return;
        case "slack":
          renderSlackChannel(common);
          return;
        case "feishu":
          renderFeishuChannel(common);
          return;
      }
    }
  }

  // Uniform 5-channel cards list
  const listWrap = document.createElement("div");
  listWrap.className = "channels-cards-list";

  for (const desc of CHANNEL_DESCRIPTORS) {
    const cfg = channels[desc.id];
    const card = document.createElement("button");
    card.type = "button";
    card.className = "channel-card";

    const iconWrap = document.createElement("div");
    iconWrap.className = "channel-icon-wrapper";
    const icon = document.createElement("span");
    icon.className = `channel-icon ${desc.iconClass}`;
    icon.setAttribute("aria-hidden", "true");
    iconWrap.appendChild(icon);

    const info = document.createElement("div");
    info.className = "channel-info";
    const label = document.createElement("div");
    label.className = "channel-label";
    label.textContent = desc.label;
    const sub = document.createElement("div");
    sub.className = "channel-desc";
    sub.textContent = desc.description;
    info.appendChild(label);
    info.appendChild(sub);

    const action = document.createElement("div");
    action.className = "channel-action";
    const badge = document.createElement("span");
    badge.className = `channel-status-badge ${cfg.enabled ? "is-enabled" : ""}`;
    badge.textContent = cfg.enabled ? "Enabled" : "Disabled";

    const chev = document.createElement("span");
    chev.className = "ui-icon icon-settings-chevron-right channel-chevron";
    chev.setAttribute("aria-hidden", "true");

    action.appendChild(badge);
    action.appendChild(chev);

    card.appendChild(iconWrap);
    card.appendChild(info);
    card.appendChild(action);

    card.addEventListener("click", () => {
      activeChannelId = desc.id;
      renderChannelsPanel(container, settingsState.getBundle() ?? bundle, host);
    });

    listWrap.appendChild(card);
  }

  container.appendChild(listWrap);
}
