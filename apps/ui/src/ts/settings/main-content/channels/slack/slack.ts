/**
 * Slack Socket Mode Channel View (`channels/slack/slack.ts`).
 */

import type { ChannelsConfig, HostKind } from "../../../../shared/types.js";
import { createTextField } from "../../../dom.js";
import { renderStandardChannelDetailView } from "../sharedForm.js";
import type { ChannelDescriptor } from "../types.js";

export function renderSlackChannel(opts: {
  container: HTMLElement;
  channels: ChannelsConfig;
  descriptor: ChannelDescriptor;
  host: HostKind;
  onBack: () => void;
  onRerender: () => void;
}): void {
  const { channels } = opts;
  const botTokenField = createTextField({
    value: channels.slack.bot_token,
    placeholder: "xoxb-...",
    secret: true,
    mono: true,
    ariaLabel: "Slack Bot User OAuth Token",
    onInput: (val) => {
      channels.slack.bot_token = val.trim();
    },
  });

  const appTokenField = createTextField({
    value: channels.slack.app_token,
    placeholder: "xapp-1-...",
    secret: true,
    mono: true,
    ariaLabel: "Slack App-Level Token",
    onInput: (val) => {
      channels.slack.app_token = val.trim();
    },
  });

  renderStandardChannelDetailView({
    ...opts,
    extraRows: [
      {
        title: "Bot User OAuth Token",
        description: "Workspace token starting with xoxb-",
        control: botTokenField.wrapper,
      },
      {
        title: "App-Level Token (Socket Mode)",
        description: "Socket Mode token starting with xapp- (connections:write)",
        control: appTokenField.wrapper,
      },
    ],
  });
}
