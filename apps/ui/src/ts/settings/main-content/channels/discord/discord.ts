/**
 * Discord Bot Channel View (`channels/discord/discord.ts`).
 */

import type { ChannelsConfig, HostKind } from "../../../../shared/types.js";
import { createTextField } from "../../../dom.js";
import { renderStandardChannelDetailView } from "../sharedForm.js";
import type { ChannelDescriptor } from "../types.js";

export function renderDiscordChannel(opts: {
  container: HTMLElement;
  channels: ChannelsConfig;
  descriptor: ChannelDescriptor;
  host: HostKind;
  onBack: () => void;
  onRerender: () => void;
}): void {
  const { channels } = opts;
  const botTokenField = createTextField({
    value: channels.discord.bot_token,
    placeholder: "MTIzNDU2Nzg5MDEyMzQ1Njc4OQ...",
    secret: true,
    mono: true,
    ariaLabel: "Discord Bot Token",
    onInput: (val) => {
      channels.discord.bot_token = val.trim();
    },
  });

  const guildField = createTextField({
    value: channels.discord.guild_id,
    placeholder: "Optional Guild (Server) snowflake ID",
    mono: true,
    ariaLabel: "Discord Guild ID",
    onInput: (val) => {
      channels.discord.guild_id = val.trim();
    },
  });

  renderStandardChannelDetailView({
    ...opts,
    extraRows: [
      {
        title: "Discord Bot Token",
        description: "Bot token from the Discord Developer Portal",
        control: botTokenField.wrapper,
      },
      {
        title: "Guild (Server) ID (Optional)",
        description: "Leave empty to allow all authorized servers and DMs",
        control: guildField.wrapper,
      },
    ],
  });
}
