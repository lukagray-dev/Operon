/**
 * Pure state, validation, and formatting helpers for Unified MCP Connectors
 * (`apps/ui/src/ts/settings/main-content/connectors/types.ts`).
 */

import type { McpServerConfig } from "../../../shared/types.js";

/** Match the retired Smithery proxy hosts rather than substrings in a URL. */
export function isRetiredMcpEndpoint(raw?: string | null): boolean {
  if (!raw) return false;
  try {
    const url = new URL(raw);
    const host = url.hostname.replace(/\.+$/, "");
    return (
      (url.protocol === "http:" || url.protocol === "https:") &&
      (host === "server.smithery.ai" || host === "run.tools" || host.endsWith(".run.tools"))
    );
  } catch {
    return false;
  }
}

/**
 * Normalizes a user-entered MCP connector ID into a safe identifier
 * (lowercase alphanumeric, underscores, and hyphens). Returns `null` if invalid.
 */
export function normalizeConnectorId(raw: string): string | null {
  const cleaned = raw
    .trim()
    .toLowerCase()
    .replace(/\s+/g, "_")
    .replace(/[^a-z0-9_-]/g, "");
  return cleaned.length > 0 ? cleaned : null;
}

/**
 * Normalizes and appends a sender identifier into `allowlist` without duplicates.
 * Exported as a pure helper for unit testing.
 */
export function addAllowlistEntry(allowlist: string[], rawEntry: string): string[] {
  const clean = rawEntry.trim();
  if (!clean || allowlist.includes(clean)) {
    return allowlist;
  }
  return [...allowlist, clean];
}

/** Splits a whitespace-delimited argument string into an `args` array. */
export function parseCommandArgs(raw: string): string[] {
  return raw
    .trim()
    .split(/\s+/)
    .filter((token) => token.length > 0);
}

/** Formats an `args` array into a single editable space-separated string. */
export function formatCommandArgs(args?: string[]): string {
  return Array.isArray(args) ? args.join(" ") : "";
}

/** Builds a clean default `McpServerConfig` for newly added connectors. */
export function createDefaultMcpServer(transport: "stdio" | "http" = "stdio"): McpServerConfig {
  if (transport === "http") {
    return {
      enabled: true,
      transport: "http",
      url: "http://localhost:3333/mcp",
      headers: {},
    };
  }
  return {
    enabled: true,
    transport: "stdio",
    command: "npx",
    args: ["-y"],
    env: {},
  };
}
