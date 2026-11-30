/**
 * Shared TypeScript wire contracts for JSON-RPC 2.0 and host detection.
 */

export type HostKind = "mobile" | "desktop" | "vscode" | "chrome";

export interface JsonRpcRequest {
  jsonrpc: "2.0";
  id: number;
  method: string;
  params: Record<string, unknown>;
}

export interface JsonRpcErrorPayload {
  code: number;
  message: string;
  data?: unknown;
}

export interface JsonRpcResponse<T = unknown> {
  jsonrpc: "2.0";
  id: number | string | null;
  result?: T;
  error?: JsonRpcErrorPayload;
}
