/**
 * Canonical Settings categories matching `apps/ui/src/ts/settings/main-content/`.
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
    description: "Tool kill switch, directory allowlists, and 3-state execution rules.",
  },
  {
    id: "browser",
    label: "Browser",
    iconClass: "icon-settings-browser",
    description: "Built-in browser defaults, search engine, downloads, and agent tool target.",
  },
  {
    id: "connectors",
    label: "Connectors",
    iconClass: "icon-settings-connectors",
    description: "Prebuilt MCP servers, transport endpoints, and inbound allowlists.",
  },
  {
    id: "schedule",
    label: "Schedule",
    iconClass: "icon-sidebar-automation",
    description: "Manage recurring Work tasks on this device.",
  },
  {
    id: "memory",
    label: "Memory",
    iconClass: "icon-settings-memory",
    description: "Inspect and edit persistent Markdown files (SOUL.md, MEMORY.md).",
  },
  {
    id: "about",
    label: "About",
    iconClass: "icon-settings-about",
    description: "Operon version metadata, capabilities, docs, and issue links.",
  },
];
