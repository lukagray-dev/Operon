/**
 * Feishu / Lark Channel View (`channels/feishu/feishu.ts`).
 */

import type { ChannelsConfig, HostKind } from "../../../../shared/types.js";
import { createSegmentedControl, createTextField } from "../../../dom.js";
import { renderStandardChannelDetailView } from "../sharedForm.js";
import type { ChannelDescriptor } from "../types.js";

export function renderFeishuChannel(opts: {
  container: HTMLElement;
  channels: ChannelsConfig;
  descriptor: ChannelDescriptor;
  host: HostKind;
  onBack: () => void;
  onRerender: () => void;
}): void {
  const { channels } = opts;

  const domainControl = createSegmentedControl<"feishu" | "lark">({
    ariaLabel: "Feishu / Lark Domain",
    selectedValue: channels.feishu.domain,
    options: [
      { value: "feishu", label: "Feishu (CN)" },
      { value: "lark", label: "Lark (Global)" },
    ],
    onSelect: (val) => {
      channels.feishu.domain = val;
    },
  });

  const appIdField = createTextField({
    value: channels.feishu.app_id,
    placeholder: "cli_a1b2c3d4e5f6...",
    mono: true,
    ariaLabel: "Feishu App ID",
    onInput: (val) => {
      channels.feishu.app_id = val.trim();
    },
  });

  const appSecretField = createTextField({
    value: channels.feishu.app_secret,
    placeholder: "App Secret",
    secret: true,
    mono: true,
    ariaLabel: "Feishu App Secret",
    onInput: (val) => {
      channels.feishu.app_secret = val.trim();
    },
  });

  renderStandardChannelDetailView({
    ...opts,
    extraRows: [
      {
        title: "Platform Domain",
        description: "Select open.feishu.cn or global open.larksuite.com",
        control: domainControl,
      },
      {
        title: "App ID",
        description: "Self-built app identifier from Feishu / Lark Open Platform",
        control: appIdField.wrapper,
      },
      {
        title: "App Secret",
        description: "Self-built app secret key",
        control: appSecretField.wrapper,
      },
    ],
  });
}
