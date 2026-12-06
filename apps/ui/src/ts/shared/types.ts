/**
 * Shared TypeScript wire contracts for JSON-RPC 2.0, host detection,
 * session manifests, Google OAuth status, and Desktop shell window controls.
 *
 * Keeping all canonical types in this single file ensures feature modules
 * (such as `titlebar/` and `left-sidebar/`) and `mockTransport.ts` speak the
 * exact same schemas defined in `docs/RPC-AND-TRANSPORTS.md` and
 * `docs/STORAGE-WORKSPACE-AND-MEMORY.md`.
 */

/** Runtime surface hosting the shared static UI bundle. */
export type HostKind = "mobile" | "desktop" | "vscode" | "chrome";

/** Active operational mode inside Operon (`Work` agent vs grounded `AI Research`). */
export type SessionMode = "work" | "research";

/** Role boundary controlling memory isolation and tool permissions. */
export type SessionRole = "owner" | "guest";

/** Outbound JSON-RPC 2.0 request envelope sent by `RpcClient.call`. */
export interface JsonRpcRequest {
  jsonrpc: "2.0";
  id: number;
  method: string;
  params: Record<string, unknown>;
}

/** Standard JSON-RPC 2.0 error payload returned on request failure. */
export interface JsonRpcErrorPayload {
  code: number;
  message: string;
  data?: unknown;
}

/** Inbound JSON-RPC 2.0 response envelope correlated by `id`. */
export interface JsonRpcResponse<T = unknown> {
  jsonrpc: "2.0";
  id: number | string | null;
  result?: T;
  error?: JsonRpcErrorPayload;
}

/** Unsolicited JSON-RPC 2.0 push notification (never carries an `id`). */
export interface JsonRpcNotification<TParams = unknown> {
  jsonrpc: "2.0";
  method: string;
  params: TParams;
}

/** Google account identity cached in `~/.operon/config/profile.json`. */
export interface GoogleAccountProfile {
  sub: string;
  email: string;
  name: string;
  avatar_url: string;
}

/** Result returned by `auth.status`, `auth.signin`, and `auth.signout`. */
export interface AuthStatusResult {
  signed_in: boolean;
  account: GoogleAccountProfile | null;
}

/** Lightweight session manifest entry stored in `~/.operon/index.json`. */
export interface SessionSummary {
  id: string;
  mode: SessionMode;
  channel: string | null;
  role: SessionRole;
  title: string;
  host: HostKind | null;
  workspace_dir: string | null;
  created_at: string;
  updated_at: string;
  message_count: number;
  pinned: boolean;
  archived: boolean;
  content_hash: string;
}

/** Root `~/.operon/index.json` manifest structure. */
export interface IndexManifest {
  version: 1;
  updated_at: string;
  sessions: SessionSummary[];
}

/** Parameters accepted by `session.create`. */
export interface SessionCreateParams {
  mode?: SessionMode;
  workspace_dir?: string | null;
  title?: string;
}

/** Result returned by `session.create`, `session.rename`, `session.pin`, `session.fork`, etc. */
export interface SessionCreateResult {
  session: SessionSummary;
}

/** Result returned by `session.list`. */
export interface SessionListResult {
  sessions: SessionSummary[];
}

/** Result returned by `window.toggle_maximize` and `window.is_maximized`. */
export interface WindowMaximizedResult {
  maximized: boolean;
}

/** Generic acknowledgement result for side-effect RPC methods (`window.minimize`, etc.). */
export interface RpcOkResult {
  ok: boolean;
}

/** Payload emitted by the Rust filesystem watcher (`storage.changed`). */
export interface StorageChangedNotification {
  paths: string[];
  scopes: Array<"index" | "config" | "memory" | "session">;
}

/** Result returned by `system.ping`. */
export interface SystemPingResult {
  ok: boolean;
  version: string;
}

/** Capability flags reported by `system.info`. */
export interface SystemCapabilities {
  has_shell: boolean;
  has_browser: boolean;
  has_channels: boolean;
  has_remote: boolean;
}

/** Result returned by `system.info`. */
export interface SystemInfoResult {
  version: string;
  os: string;
  operon_home: string;
  capabilities: SystemCapabilities;
}
