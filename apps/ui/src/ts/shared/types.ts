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

/** Canonical message content blocks stored inside `<session-id>.json` (`docs/SYSTEM-PROMPT-AND-SESSIONS.md`). */
export type ContentBlock =
  | { type: "text"; text: string }
  | { type: "thinking"; text: string }
  | { type: "tool_use"; id: string; name: string; input: Record<string, unknown> }
  | { type: "tool_result"; tool_use_id: string; name: string; content: string; is_error: boolean }
  | { type: "media_ref"; media_id: string; mime_type: string; filename: string; size_bytes: number };

/** Single persisted conversation turn inside `<session-id>.json`. */
export interface SessionMessage {
  id: string;
  role: "system" | "user" | "assistant";
  kind: "message" | "turn_timestamp" | "compaction";
  timestamp: string;
  content: ContentBlock[];
}

/** Grounded web search citation metadata attached to AI Research sessions. */
export interface SourceEntry {
  index: number;
  title: string;
  url: string;
  snippet?: string;
}

/** Session-scoped task entry tracked by `todo_create` / `todo_update`. */
export interface TodoItem {
  id: string;
  content: string;
  status: "pending" | "in_progress" | "completed";
}

/** Context window consumption & sliding-compaction state (`docs/SYSTEM-PROMPT-AND-SESSIONS.md`). */
export interface SessionContextState {
  context_window_limit: number;
  last_input_tokens: number;
  compaction_threshold_ratio: number;
  active_from_message_index: number;
}

/** Full session bundle returned by `session.get`. */
export interface SessionBundle {
  version: 1;
  id: string;
  title: string;
  mode: SessionMode;
  role: SessionRole;
  host: HostKind | null;
  channel: string | null;
  workspace_dir: string | null;
  provider?: string;
  model?: string;
  created_at: string;
  updated_at: string;
  context?: SessionContextState;
  todos?: TodoItem[];
  sources?: SourceEntry[];
  messages: SessionMessage[];
}

/** Result returned by `session.get`. */
export interface SessionGetResult {
  session: SessionBundle;
}

/** Supported desktop applications for the Topbar `Open in >` submenu. */
export type OpenInTarget = "vscode" | "antigravity" | "explorer" | "terminal";

/** Parameters accepted by `shell.open_in`. */
export interface ShellOpenInParams {
  target: OpenInTarget;
  path: string;
}

/** Supported reasoning effort levels for model execution. */
export type ReasoningEffort = "off" | "low" | "medium" | "high";

/** Single model entry returned by `provider.list` / `provider.discover`. */
export interface ModelCatalogEntry {
  id: string;
  label: string;
  provider: string;
  context_window: number;
  supports_vision: boolean;
  supports_reasoning: boolean;
}

/** Provider descriptor returned by `provider.list`. */
export interface ProviderInfo {
  id: string;
  label: string;
  configured: boolean;
  models: ModelCatalogEntry[];
}

/** Mode-level default provider/model selections stored in `config/profile.json`. */
export interface ProviderListDefaults {
  research_provider: string;
  research_model: string;
  work_provider: string;
  work_model: string;
}

/** Result returned by `provider.list`. */
export interface ProviderListResult {
  providers: ProviderInfo[];
  defaults: ProviderListDefaults;
}

/** Result returned by `workspace.branches`. */
export interface WorkspaceBranchesResult {
  workspace_dir: string;
  current_branch: string;
  branches: string[];
}

/** Result returned by `workspace.checkout`. */
export interface WorkspaceCheckoutResult {
  workspace_dir: string;
  current_branch: string;
}

/** Attachment payload sent alongside a user prompt in `session.send`. */
export interface SessionSendAttachment {
  filename: string;
  mime_type: string;
  size_bytes: number;
  data_base64?: string;
}

/** Parameters accepted by `session.send`. */
export interface SessionSendParams {
  session_id: string;
  text: string;
  attachments?: SessionSendAttachment[];
  provider?: string;
  model?: string;
  reasoning_effort?: ReasoningEffort;
  auto_approve?: boolean;
}

/** Result returned by `session.send`. */
export interface SessionSendResult {
  accepted: boolean;
}

/** Streaming `session.event` union emitted by `operon-bridge` (`docs/RPC-AND-TRANSPORTS.md`). */
export type SessionEventPayload =
  | { type: "WorkSpanTick"; span_id: string; duration_ms: number }
  | { type: "ThinkingDelta"; text: string }
  | { type: "TextDelta"; text: string }
  | { type: "WorkSpanClosed"; span_id: string; duration_ms: number }
  | { type: "TokenUsageUpdated"; input_tokens: number; output_tokens: number; context_window_limit: number }
  | { type: "TurnComplete" }
  | { type: "Done" }
  | { type: "Cancelled" }
  | { type: "Error"; message: string };

/** Unsolicited `session.event` JSON-RPC 2.0 notification payload. */
export interface SessionEventNotification {
  session_id: string;
  event: SessionEventPayload;
}
