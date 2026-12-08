/**
 * Telegram Bot Channel View (`channels/telegram/telegram.ts`).
 */

import type { ChannelsConfig, HostKind } from "../../../../shared/types.js";
import { createTextField } from "../../../dom.js";
import { renderStandardChannelDetailView } from "../sharedForm.js";
import type { ChannelDescriptor } from "../types.js";

export function renderTelegramChannel(opts: {
  container: HTMLElement;
  channels: ChannelsConfig;
  descriptor: ChannelDescriptor;
  host: HostKind;
  onBack: () => void;
  onRerender: () => void;
}): void {
  const { channels } = opts;
  const botTokenField = createTextField({
    value: channels.telegram.bot_token,
    placeholder: "123456789:ABCdefGhIJKlmNoPQRsTUVwxyZ",
    secret: true,
    mono: true,
    ariaLabel: "Telegram Bot Token",
    onInput: (val) => {
      channels.telegram.bot_token = val.trim();
    },
  });

  renderStandardChannelDetailView({
    ...opts,
    extraRows: [
      {
        title: "Telegram Bot Token",
        description: "Bot API token obtained from @BotFather",
        control: botTokenField.wrapper,
      },
    ],
  });
}
