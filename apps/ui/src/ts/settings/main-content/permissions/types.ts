/**
 * Tool group metadata & policy descriptors for Permissions Settings
 * (`permissions/types.ts`).
 */

import type {
  PermissionGroupMode,
  PermissionPolicyDecision,
  ToolGroupPolicy,
} from "../../../shared/types.js";

export interface ToolDescriptor {
  key: string;
  label: string;
  description: string;
  highRisk?: boolean;
}

/** Converts snake_case or kebab-case MCP tool identifiers into user-friendly Title Case. */
export function formatFriendlyToolName(rawName: string): string {
  return rawName
    .trim()
    .split(/[_-]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

export const FS_TOOL_DESCRIPTORS: readonly ToolDescriptor[] = [
  {
    key: "read_file",
    label: "Read File",
    description: "Read a UTF-8 text file within allowlisted directories",
  },
  {
    key: "write_file",
    label: "Write File",
    description: "Create, overwrite, or append files",
    highRisk: true,
  },
  {
    key: "edit_file",
    label: "Edit File",
    description: "Apply surgical search-and-replace edits",
    highRisk: true,
  },
  {
    key: "grep_search",
    label: "Search File Contents",
    description: "Search file contents via regular expressions",
  },
  {
    key: "glob_search",
    label: "Find Files by Pattern",
    description: "Locate files matching glob patterns",
  },
  {
    key: "list_dir",
    label: "List Directory",
    description: "List directory entries and file sizes",
  },
  {
    key: "view_media",
    label: "View Media",
    description: "Load images and videos into visual context",
  },
];

export const GLOBAL_TOOL_DESCRIPTORS: readonly ToolDescriptor[] = [
  { key: "web_search", label: "Web Search", description: "Search the live web via DuckDuckGo" },
  { key: "web_fetch", label: "Fetch Webpage", description: "Fetch and extract webpage Markdown" },
  {
    key: "run_command",
    label: "Run Shell Command",
    description: "Execute non-interactive shell commands on host OS",
    highRisk: true,
  },
  {
    key: "manage_task",
    label: "Manage Background Tasks",
    description: "List, inspect, send input to, or kill background shell tasks",
  },
  {
    key: "subagent",
    label: "Spawn Subagent",
    description: "Delegate subtasks to isolated child worker agents",
  },
  {
    key: "memory_search",
    label: "Search Memory",
    description: "Search role-isolated Markdown memory",
  },
  {
    key: "memory_read",
    label: "Read Memory",
    description: "Read SOUL.md, MEMORY.md, or topic files",
  },
  {
    key: "memory_write",
    label: "Write Memory",
    description: "Create, overwrite, or append memory files",
  },
  {
    key: "memory_edit",
    label: "Edit Memory",
    description: "Patch lines inside existing memory files",
  },
  {
    key: "cron_create",
    label: "Create schedule",
    description: "Create recurring Work tasks.",
    highRisk: true,
  },
  {
    key: "cron_edit",
    label: "Edit schedule",
    description: "Change or pause an existing task.",
    highRisk: true,
  },
  {
    key: "cron_delete",
    label: "Delete schedule",
    description: "Remove a scheduled task.",
    highRisk: true,
  },
  {
    key: "cron_list",
    label: "List schedules",
    description: "Read scheduled tasks and their run status.",
  },
  {
    key: "memory_list",
    label: "List Memory",
    description: "List files in the active role memory root",
  },
  {
    key: "memory_delete",
    label: "Delete Memory",
    description: "Delete non-core topic memory files",
  },
];

export const BROWSER_TOOL_DESCRIPTORS: readonly ToolDescriptor[] = [
  {
    key: "browser_tabs",
    label: "Browser Tabs",
    description: "List, switch, open, and close browser tabs",
  },
  {
    key: "browser_navigate",
    label: "Navigate Page",
    description: "Navigate browser tabs to HTTP(S) URLs",
    highRisk: true,
  },
  {
    key: "browser_snapshot",
    label: "Capture Page Snapshot",
    description: "Read page text and interactive accessibility tree refs",
  },
  {
    key: "browser_click",
    label: "Click Element",
    description: "Click or toggle interactive page elements",
    highRisk: true,
  },
  {
    key: "browser_fill",
    label: "Fill Form Fields",
    description: "Batch-fill form inputs using profile autofill",
    highRisk: true,
  },
  { key: "browser_scroll", label: "Scroll Page", description: "Scroll viewport or target element" },
];

/** Resolves effective `"allow" | "ask" | "deny"` for a single tool inside `group`. */
export function resolveEffectiveToolDecision(
  group: ToolGroupPolicy,
  toolKey: string,
): PermissionPolicyDecision {
  if (group.mode === "allow_all") return "allow";
  if (group.mode === "ask_all") return "ask";
  if (group.mode === "deny_all") return "deny";
  const val = group[toolKey];
  return val === "allow" || val === "ask" || val === "deny" ? val : "deny";
}

/** Maps group `mode` into a 3-state indicator (`"custom"` returns `null`). */
export function groupModeToTriState(mode: PermissionGroupMode): PermissionPolicyDecision | null {
  if (mode === "allow_all") return "allow";
  if (mode === "ask_all") return "ask";
  if (mode === "deny_all") return "deny";
  return null;
}
