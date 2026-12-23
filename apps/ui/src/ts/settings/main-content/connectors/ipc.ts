/**
 * JSON-RPC 2.0 adapter for Unified MCP Connectors (`connectors/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { McpConfig, McpMarketplaceSource, PermissionsConfig } from "../../../shared/types.js";
import { saveMcpConfigIpc } from "../../ipc.js";

/** Result returned by `mcp.test`. */
export interface McpTestResult {
  ok: boolean;
  server_id: string;
  tools: string[];
  message: string;
  permissions?: PermissionsConfig;
  requires_sign_in?: boolean;
}

export interface McpCatalogRemote {
  type: string;
  url: string;
  headers: { name: string; required: boolean }[];
}

export interface McpCatalogSkill {
  name: string;
  description: string;
}

export interface McpCatalogServer {
  name: string;
  title: string | null;
  description: string;
  version?: string;
  website?: string;
  icon?: string;
  repository?: { url: string };
  marketplace?: string;
  health?: string;
  remotes: McpCatalogRemote[];
  packages: McpCatalogPackage[];
  setup?: string;
  external_git?: string;
  skills?: McpCatalogSkill[];
}

export interface McpCatalogPackage {
  registry_type: string;
  identifier: string;
  version?: string | null;
  installable?: boolean;
}

export interface InstalledMcpConnector {
  id: string;
  mcp: McpConfig;
}

/** Resolve publisher artwork through the host without widening the Settings CSP. */
export async function loadMcpIconIpc(url: string): Promise<string | null> {
  const { data } = await getRpc().call<{ data: string | null }>("mcp.icon", { url });
  return data;
}

export interface McpCatalogPage {
  servers: McpCatalogServer[];
  next_cursor: string | null;
}

/** Search a built-in or saved MCP Registry with the same filter for each page. */
export function browseMcpCatalogIpc(
  search: string,
  cursor?: string,
  registryUrl?: string,
): Promise<McpCatalogPage> {
  return getRpc().call<McpCatalogPage>("mcp.browse", {
    search,
    cursor,
    ...(registryUrl ? { registry_url: registryUrl } : {}),
  });
}

/** Resolve a saved catalog by identity. Checkout options come from the daemon's settings. */
export function browseMcpMarketplaceIpc(
  source: McpMarketplaceSource,
  plugin?: { name: string; url: string },
): Promise<McpCatalogPage> {
  return getRpc().call<McpCatalogPage>("mcp.marketplace", {
    source: source.source,
    ref: source.ref,
    plugin,
  });
}

export function installMcpNpmIpc(
  name: string,
  pkg: McpCatalogPackage,
  registryUrl?: string,
): Promise<InstalledMcpConnector> {
  return getRpc().call<InstalledMcpConnector>("mcp.install_npm", {
    name,
    identifier: pkg.identifier,
    version: pkg.version,
    ...(registryUrl ? { registry_url: registryUrl } : {}),
  });
}

export function importMcpArchiveIpc(data: string): Promise<InstalledMcpConnector> {
  return getRpc().call<InstalledMcpConnector>("mcp.import_archive", { data });
}

export function installMcpMarketplaceIpc(
  source: McpMarketplaceSource,
  name: string,
  url?: string,
): Promise<InstalledMcpConnector> {
  return getRpc().call<InstalledMcpConnector>("mcp.install_marketplace", {
    source: source.source,
    ref: source.ref,
    name,
    url,
  });
}

/** Persists `config/mcp.json` atomically via `settings.save_mcp`. */
export function persistMcpConfigIpc(mcp: McpConfig): Promise<{ ok: boolean; mcp: McpConfig }> {
  return saveMcpConfigIpc(mcp);
}

/** Probes a configured MCP connector (`initialize` + `tools/list`) via `mcp.test`. */
export function testMcpConnectionIpc(serverId: string): Promise<McpTestResult> {
  return getRpc().call<McpTestResult>("mcp.test", { server_id: serverId });
}

/** The desktop daemon opens the browser and completes the loopback callback. */
export function signInMcpIpc(serverId: string): Promise<{ ok: boolean }> {
  return getRpc().call<{ ok: boolean }>("mcp.signin", { server_id: serverId });
}

export function discoverMcpSkillsIpc(
  serverId: string,
): Promise<{ ok: boolean; mcp: McpConfig; count: number }> {
  return getRpc().call<{ ok: boolean; mcp: McpConfig; count: number }>("mcp.discover_skills", {
    server_id: serverId,
  });
}
