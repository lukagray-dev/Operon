/**
 * Canonical 7 Settings categories matching `apps/ui/src/ts/settings/main-content/`.
 */

import type { SettingsCategoryItem } from "./types.js";

export const SETTINGS_CATEGORIES: readonly SettingsCategoryItem[] = [
  {
    id: "general",
    label: "General",
    iconClass: "icon-settings-general",
    description: "Google account sync, default workspaces, autofill, and behavior.",
  },
  {
    id: "appearance",
    label: "Appearance",
    iconClass: "icon-settings-appearance",
    description: "Bundled fonts, code and table themes, and 60fps thinking orbs.",
  },
  {
    id: "models",
    label: "Models",
    iconClass: "icon-settings-models",
    description: "BYOK providers, API keys, model discovery, and mode defaults.",
  },
  {
    id: "permissions",
    label: "Permissions",
    iconClass: "icon-settings-permissions",
    description: "Owner/Guest tool kill switches, directory allowlists, and policies.",
  },
  {
    id: "channels",
    label: "Connectors",
    iconClass: "icon-settings-channels",
    description: "WhatsApp, Telegram, Discord, Slack, and Feishu / Lark connectors.",
  },
  {
    id: "memory",
    label: "Memory",
    iconClass: "icon-settings-memory",
    description: "Inspect and edit role-isolated Markdown files (SOUL.md, MEMORY.md).",
  },
  {
    id: "about",
    label: "About",
    iconClass: "icon-settings-about",
    description: "Operon version metadata, capabilities, docs, and issue links.",
  },
];
