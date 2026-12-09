/**
 * JSON-RPC 2.0 adapter for Unified MCP Connectors (`connectors/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { McpConfig } from "../../../shared/types.js";
import { saveMcpConfigIpc } from "../../ipc.js";

/** Result returned by `mcp.test`. */
export interface McpTestResult {
  ok: boolean;
  server_id: string;
  tools: string[];
  message: string;
}

/** Persists `config/mcp.json` atomically via `settings.save_mcp`. */
export function persistMcpConfigIpc(mcp: McpConfig): Promise<{ ok: boolean; mcp: McpConfig }> {
  return saveMcpConfigIpc(mcp);
}

/** Probes a configured MCP connector (`initialize` + `tools/list`) via `mcp.test`. */
export function testMcpConnectionIpc(serverId: string): Promise<McpTestResult> {
  return getRpc().call<McpTestResult>("mcp.test", { server_id: serverId });
}
