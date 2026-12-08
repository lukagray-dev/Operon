/**
 * Uniform descriptor metadata for all 5 messaging connectors
 * (`whatsapp`, `telegram`, `discord`, `slack`, `feishu`).
 */

import type { ChannelId } from "../../../shared/types.js";

export interface ChannelDescriptor {
  id: ChannelId;
  label: string;
  description: string;
  iconClass: string;
  allowlistPlaceholder: string;
  allowlistHint: string;
}

export const CHANNEL_DESCRIPTORS: readonly ChannelDescriptor[] = [
  {
    id: "whatsapp",
    label: "WhatsApp",
    description: "Multi-device QR/pairing bridge with Owner phone allowlist.",
    iconClass: "icon-channel-whatsapp",
    allowlistPlaceholder: "+919876543210",
    allowlistHint: "E.164 phone numbers elevated to Owner permissions",
  },
  {
    id: "telegram",
    label: "Telegram",
    description: "Telegram Bot API connector with Owner numeric ID allowlist.",
    iconClass: "icon-channel-telegram",
    allowlistPlaceholder: "123456789",
    allowlistHint: "Telegram numeric user or chat IDs elevated to Owner",
  },
  {
    id: "discord",
    label: "Discord",
    description: "Discord Bot gateway with optional Guild restriction.",
    iconClass: "icon-channel-discord",
    allowlistPlaceholder: "987654321098765432",
    allowlistHint: "Discord snowflake user IDs elevated to Owner",
  },
  {
    id: "slack",
    label: "Slack",
    description: "Slack Socket Mode bot + app-level token connector.",
    iconClass: "icon-channel-slack",
    allowlistPlaceholder: "U0123456789",
    allowlistHint: "Slack member IDs elevated to Owner",
  },
  {
    id: "feishu",
    label: "Feishu / Lark",
    description: "Feishu China & Global Lark WebSocket app connector.",
    iconClass: "icon-channel-feishu",
    allowlistPlaceholder: "ou_1234567890abcdef",
    allowlistHint: "Feishu / Lark Open IDs elevated to Owner",
  },
];
