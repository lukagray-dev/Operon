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
  connector_id: string | null;
  title: string;
  host: HostKind | null;
  workspace_dir: string | null;
  created_at: string;
  updated_at: string;
  message_count: number;
  pinned: boolean;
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
  host?: HostKind;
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

export type ShellNotifyKind = "permission_request" | "response_complete";

export interface ShellNotifyParams {
  title: string;
  body: string;
  kind: ShellNotifyKind;
}

export type UpdateStatusKind =
  "idle" | "checking" | "up-to-date" | "downloading" | "ready" | "error";

export interface UpdateStatusPayload {
  status: UpdateStatusKind;
  currentVersion: string;
  availableVersion: string | null;
  releaseUrl: string | null;
  sha256Verified: boolean;
  errorMessage: string | null;
  arch: string;
  installKind: string;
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
  has_connectors: boolean;
  has_remote: boolean;
}

/** Result returned by `system.info`. */
export interface SystemInfoResult {
  version: string;
  os: string;
  operon_home: string;
  capabilities: SystemCapabilities;
}

/** Tool permission decision recorded on `tool_use` blocks (`docs/PERMISSION-and-TOOLS.md`). */
export type PermissionPolicyDecision = "allow" | "ask" | "deny";

/** Approval response decisions dispatched by `approval.respond` (`docs/RPC-AND-TRANSPORTS.md`). */
export type ApprovalDecision = "allow" | "deny" | "allow_once" | "allow_and_add";

/** Permission audit record persisted inside `tool_use` blocks. */
export interface PermissionRecord {
  decision: PermissionPolicyDecision;
  scope?: string;
}

/** Canonical message content blocks stored inside `<session-id>.json` (`docs/SYSTEM-PROMPT-AND-SESSIONS.md`). */
export type ContentBlock =
  | { type: "text"; text: string }
  | { type: "thinking"; text: string; provider_meta?: Record<string, unknown> }
  | {
      type: "tool_use";
      id: string;
      name: string;
      input: Record<string, unknown>;
      permission?: PermissionRecord | null;
      subagent_session_id?: string | null;
    }
  | {
      type: "tool_result";
      tool_use_id: string;
      name: string;
      content: string;
      is_error: boolean;
      duration_ms?: number;
      assigned_source_indices?: number[];
      file_outcomes?: FileOutcome[];
    }
  | {
      type: "media_ref";
      media_id: string;
      mime_type: string;
      filename: string;
      size_bytes: number;
    };

/** Antigravity-style thinking/tool work-span timer persisted on assistant messages. */
export interface WorkSpan {
  id: string;
  started_at: string;
  ended_at: string;
  duration_ms: number;
  before_content_index: number;
}

/** Token usage metadata stored per assistant turn. */
export interface MessageUsage {
  input_tokens: number;
  output_tokens: number;
}

/** Per-message rating value stored on `role: "assistant"` turns. */
export type MessageFeedbackValue = "like" | "dislike" | null;

/** Metadata attached to `kind: "compaction"` system checkpoints. */
export interface CompactionRecord {
  tokens_before: number;
  tokens_after: number;
  summary?: string;
}

/** Single persisted conversation turn inside `<session-id>.json`. */
export interface SessionMessage {
  id: string;
  role: "system" | "user" | "assistant" | "tool";
  kind: "message" | "turn_timestamp" | "compaction" | "tool_result";
  timestamp: string;
  provider?: string;
  model?: string;
  feedback?: MessageFeedbackValue;
  feedback_updated_at?: string | null;
  usage?: MessageUsage;
  work_spans?: WorkSpan[];
  cited_source_indices?: number[];
  compaction?: CompactionRecord;
  content: ContentBlock[];
}

/** Grounded web search citation metadata attached to AI Research sessions. */
export interface SourceEntry {
  index: number;
  title: string;
  url: string;
  domain?: string;
  snippet?: string;
  favicon_url?: string;
  fetched_full_text?: boolean;
}

/** Status values for a session-scoped todo checklist entry. */
export type TodoStatus = "pending" | "in_progress" | "completed";

/** Session-scoped task entry tracked by `todo_create` / `todo_update`. */
export interface TodoItem {
  id: string;
  content: string;
  status: TodoStatus;
}

/** Lineage metadata recorded on forked sessions (`session.fork`). */
export interface ForkedFromMetadata {
  session_id: string;
  message_id: string;
  forked_at: string;
}

/** Context window consumption & sliding-compaction state (`docs/SYSTEM-PROMPT-AND-SESSIONS.md`). */
export interface SessionContextState {
  context_window_limit: number;
  last_input_tokens: number;
  compaction_threshold_ratio: number;
  active_from_message_index: number;
}

/** Full session bundle returned by `session.get` (also used for `sub_<ULID>.json` traces). */
export interface SessionBundle {
  version: 1;
  id: string;
  title: string;
  mode: SessionMode;
  host: HostKind | null;
  connector_id: string | null;
  connector_peer_id?: string | null;
  mcp_server_ids?: string[];
  parent_session_id?: string | null;
  forked_from?: ForkedFromMetadata | null;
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

/** Result returned by `session.feedback`. */
export interface SessionFeedbackResult {
  ok: boolean;
  feedback: MessageFeedbackValue;
  feedback_updated_at: string | null;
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

/** Result returned by `provider.model_metadata`. */
export interface ProviderModelMetadataResult {
  provider_id: string;
  model_id: string;
  context_window: number;
  max_output_tokens: number;
  supports_vision: boolean;
  supports_video: boolean;
  supports_reasoning: boolean;
}

/** Result returned by `workspace.branches`. */
export interface WorkspaceBranchesResult {
  workspace_dir: string;
  is_git_repo?: boolean;
  current_branch: string | null;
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
  edit?: { message_id: string; retained_media_ids: string[] };
  provider?: string;
  model?: string;
  reasoning_effort?: ReasoningEffort;
  auto_approve?: boolean;
  plan_mode?: boolean;
  grill_mode?: boolean;
  /** MCP connector selected through the Work composer slash menu. */
  mcp_server_id?: string;
}

/** Parameters accepted by `session.compact`. */
export interface SessionCompactParams {
  session_id: string;
  instructions?: string;
  provider?: string;
  model?: string;
}

/** Result returned by `session.send`. */
export interface SessionSendResult {
  accepted: boolean;
}

/** Streaming `session.event` union emitted by `operon-bridge` (`docs/RPC-AND-TRANSPORTS.md`). */
export type SessionEventPayload =
  | { type: "WorkSpanTick"; span_id: string; duration_ms: number }
  | { type: "ThinkingDelta"; text: string }
  | { type: "ToolCallStart"; call_id: string; name: string }
  | { type: "ToolCallArgsReady"; call_id: string; name: string; args_json: string }
  | { type: "ToolCallProgress"; call_id: string; message: string }
  | {
      type: "ToolCallResult";
      call_id: string;
      name: string;
      is_error: boolean;
      content: string;
      duration_ms?: number;
      assigned_source_indices?: number[];
      file_outcomes?: FileOutcome[];
    }
  | { type: "TodosUpdated"; todos: TodoItem[] }
  | { type: "TextDelta"; text: string }
  | {
      type: "WorkSpanClosed";
      span_id: string;
      duration_ms: number;
      before_content_index?: number;
    }
  | {
      type: "AskQuestion";
      request_id: string;
      question: string;
      options: string[];
      subagent_session_id?: string | null;
    }
  | {
      type: "ApprovalRequired";
      request_id: string;
      tool: string;
      path?: string | null;
      reason: string;
      args_json: string;
    }
  | {
      type: "OutOfBoundsDirPrompt";
      request_id: string;
      tool: string;
      path: string;
      reason: string;
      args_json: string;
    }
  | {
      type: "SubagentSpawned";
      call_id: string;
      subagent_session_id: string;
      title: string;
    }
  | {
      type: "SubagentProgress";
      subagent_session_id: string;
      message: string;
    }
  | {
      type: "SubagentCompleted";
      call_id: string;
      subagent_session_id: string;
      summary: string;
    }
  | {
      type: "SubagentFailed";
      call_id: string;
      subagent_session_id: string;
      error: string;
    }
  | { type: "CompactionStarted"; tokens_before: number }
  | {
      type: "CompactionOccurred";
      tokens_before: number;
      tokens_after: number;
      active_from_message_index: number;
      summary: string;
    }
  | {
      type: "TokenUsageUpdated";
      input_tokens: number;
      output_tokens: number;
      context_window_limit: number;
    }
  | { type: "TurnComplete" }
  | { type: "Done" }
  | { type: "Cancelled" }
  | { type: "Error"; message: string };

/** Unsolicited `session.event` JSON-RPC 2.0 notification payload. */
export interface SessionEventNotification {
  session_id: string;
  event: SessionEventPayload;
}

/** Active view mode for the shared `index.html` bundle (`workspace` chat vs `settings` tab). */
export type AppViewKind = "workspace" | "settings";

/** Canonical 9 Settings categories matching `apps/ui/src/ts/settings/main-content/`. */
export type SettingsTabId =
  | "general"
  | "appearance"
  | "models"
  | "permissions"
  | "browser"
  | "connectors"
  | "schedule"
  | "memory"
  | "about";

/** Bundled monospace font names persisted in `config/config.json`. */
export type MonoFontName = "KodeMono" | "JetBrains Mono" | "Fira Code";

/** Bundled assistant prose font names persisted in `config/config.json`. */
export type AssistantFontName = "Literata" | "Lora" | "Merriweather";

/** Bundled UI chrome font names persisted in `config/config.json`. */
export type UiFontName = "OpenSans" | "Roboto" | "Inter";

/** Code block visual themes selectable in Appearance settings. */
export type CodeBlockThemeId = "github-dark" | "midnight-oled" | "tokyo-night" | "monokai-matrix";

/** Markdown table visual styles selectable in Appearance settings. */
export type TableThemeId = "github-dark" | "modern-minimal" | "zebra-striped" | "boxed-grid";

/** Particle animation style for the 60fps Thinking Orb (`orb-renderer.ts`). */
export type ThinkingOrbStyleId = "composing" | "shaping" | "working" | "connecting";

/** Desktop window close action (`0` = Exit App, `1` = Minimize to Tray). */
export type CloseButtonAction = 0 | 1;

/** Visual presentation preferences stored under `config.json -> ui`. */
export interface AppUiPreferences {
  mono_font: MonoFontName;
  assistant_font: AssistantFontName;
  ui_font: UiFontName;
  code_block_theme: CodeBlockThemeId;
  show_line_numbers: boolean;
  highlight_inline_code: boolean;
  table_theme: TableThemeId;
  thinking_orb_style: ThinkingOrbStyleId;
  orb_speed_multiplier: number;
  show_live_orb: boolean;
}

/** Desktop & session behavior defaults stored under `config.json -> behavior`. */
export interface AppBehaviorConfig {
  autostart_enabled: boolean;
  minimize_to_tray_enabled: boolean;
  start_minimized: boolean;
  close_button_action: CloseButtonAction;
  global_auto_approve_default: boolean;
  auto_scroll_stream: boolean;
  notify_on_permission_request: boolean;
  notify_on_response_complete: boolean;
  auto_collapse_reasoning_tools: boolean;
  auto_update_checks: boolean;
  telemetry_enabled: boolean;
  compaction_threshold_ratio: number;
}

/** Target browser used when opening web links from chat or UI. */
export type BrowserLinkTarget = "builtin" | "external";

/** Target browser used when executing agent `browser_*` automation tools. */
export type AgentBrowserTarget = "builtin" | "external";

/** Policy for `window.open` / `target="_blank"` popups inside Desktop's built-in browser. */
export type BrowserPopupPolicy = "block_notify" | "new_tab" | "external";

/** Search engine used for non-URL omnibox queries in the built-in browser. */
export type BrowserSearchEngine = "google" | "duckduckgo" | "bing" | "custom";

/** Built-in & agent browser preferences stored under `config.json -> browser`. */
export interface AppBrowserConfig {
  open_links_in: BrowserLinkTarget;
  agent_browser_target: AgentBrowserTarget;
  search_engine: BrowserSearchEngine;
  custom_search_url: string;
  home_url: string;
  ask_download_location: boolean;
  default_download_dir: string;
  popup_policy: BrowserPopupPolicy;
  persistent_profile: boolean;
  devtools_enabled: boolean;
  headless_browser?: boolean;
}

/** Root `~/.operon/config/config.json` application configuration schema. */
export interface AppConfig {
  version: 1;
  ui: AppUiPreferences;
  workspace: {
    default_dir: string;
  };
  sync: {
    drive_enabled: boolean;
    max_media_sync_bytes: number;
    google_client_id?: string;
    google_client_secret?: string;
    remote_enabled?: boolean;
    remote_allow_terminal_and_apps?: boolean;
    firebase_database_url?: string;
  };
  behavior: AppBehaviorConfig;
  browser?: AppBrowserConfig;
}

/** Single BYOK LLM provider entry stored in `~/.operon/config/profile.json`. */
export interface ProviderConfigEntry {
  api_key: string;
  base_url: string;
  enabled: boolean;
}

/** Form autofill data stored in `profile.json -> autofill` for `browser_fill`. */
export interface AutofillProfile {
  full_name: string;
  email: string;
  phone: string;
  location: string;
  links: {
    github: string;
    linkedin: string;
    portfolio: string;
  };
  custom_fields: Record<string, string>;
}

/** Root `~/.operon/config/profile.json` identity, BYOK keys, defaults & autofill schema. */
export interface ProfileConfig {
  version: 1;
  google_account: GoogleAccountProfile | null;
  providers: Record<string, ProviderConfigEntry>;
  defaults: ProviderListDefaults;
  autofill: AutofillProfile;
}

/** Group-level permission preset (`allow_all` | `ask_all` | `deny_all` | `custom`). */
export type PermissionGroupMode = "allow_all" | "ask_all" | "deny_all" | "custom";

/** Tool group map storing group `mode` alongside per-tool `allow` / `ask` / `deny` states. */
export interface ToolGroupPolicy {
  mode: PermissionGroupMode;
  [toolName: string]: PermissionPolicyDecision | PermissionGroupMode;
}

/** Root `~/.operon/config/permissions.json` schema (`docs/PERMISSION-and-TOOLS.md`). */
export interface PermissionsConfig {
  version: 1;
  tools_enabled: boolean;
  allowed_directories: string[];
  fs_tools: ToolGroupPolicy;
  global_tools: ToolGroupPolicy;
  browser_tools?: ToolGroupPolicy;
  mcp_tools: {
    servers: Record<string, ToolGroupPolicy>;
  };
}

/** Optional inbound listener & sender allowlist for an MCP connector in `config/mcp.json`. */
export interface McpInboundConfig {
  enabled: boolean;
  allowlist: string[];
  workspace_dir: string;
}

/** Discovered skill directory bundled with an installed MCP connector. */
export interface McpSkillConfig {
  id: string;
  name: string;
  description: string;
  dir: string;
  path: string;
  enabled: boolean;
}

/** Single MCP connector entry inside `~/.operon/config/mcp.json`. */
export interface McpServerConfig {
  enabled: boolean;
  transport: "stdio" | "http" | "skills";
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  url?: string;
  headers?: Record<string, string>;
  inbound?: McpInboundConfig;
  presentation?: McpPresentation;
  skills?: McpSkillConfig[];
}

export interface McpPresentation {
  title?: string;
  description?: string;
  source?: string;
  version?: string;
  website?: string;
  repository?: string;
  icon?: string;
}

/** Root `~/.operon/config/mcp.json` schema. */
/** Saved marketplace or MCP Registry source metadata used by Connector Settings. */
export interface McpMarketplaceSource {
  source: string;
  kind?: "git" | "registry";
  ref?: string;
  sparse_paths?: string[];
}

export interface McpConfig {
  marketplaces?: McpMarketplaceSource[];
  version: 1;
  servers: Record<string, McpServerConfig>;
}

/** Single scheduled job entry inside `~/.operon/config/cron.json`. */
export interface CronJobConfig {
  id: string;
  name: string;
  enabled: boolean;
  schedule: string;
  timezone?: string | null;
  workspace_dir?: string | null;
  last_session_id?: string | null;
  model_selection?: { provider: string; model: string } | null;
  mode: SessionMode;
  prompt: string;
  delivery: {
    connector_id: string;
    target_id: string;
  } | null;
  last_run_at: string | null;
  last_status: string | null;
}

/** Root `~/.operon/config/cron.json` schema. */
export interface CronConfig {
  version: 1;
  jobs: CronJobConfig[];
}

/** Full configuration bundle returned by `settings.get` (`docs/RPC-AND-TRANSPORTS.md`). */
export interface SettingsBundle {
  app: AppConfig;
  profile_redacted: ProfileConfig;
  permissions: PermissionsConfig;
  mcp: McpConfig;
  cron: CronConfig;
}

/** Metadata entry for a persistent Markdown file under `~/.operon/memory/`. */
export interface MemoryFileEntry {
  filename: string;
  size_bytes: number;
  updated_at: string;
  protected: boolean;
}

/** File payload returned by `settings.memory_read`. */
export interface MemoryFileContent {
  filename: string;
  content: string;
  protected: boolean;
}

/** Result returned by `sync.now`. */
export interface SyncNowResult {
  ok: boolean;
  synced_at: string;
  uploaded?: number;
  downloaded?: number;
  conflicts?: number;
  deleted?: number;
}

/** Paired Desktop / VS Code / Chrome host descriptor returned by `remote.devices`. */
export interface RemoteDeviceInfo {
  device_id: string;
  peer_key?: string;
  name: string;
  host: HostKind;
  workspace_dir?: string | null;
  online: boolean;
  last_seen_ms?: number | null;
}

/** Lightweight descriptor for an open Right Sidebar tab mirrored over Remote Control. */
export interface RemoteMirroredTab {
  id: string;
  kind: string;
  title: string;
  file_path?: string | null;
  url?: string | null;
}

/** Mirrored UI navigation, panel, tabs, model, and approval state exchanged for full AnyDesk control. */
export interface RemoteUiState {
  active_mode: SessionMode;
  active_session_id?: string | null;
  workspace_dir?: string | null;
  active_branch_name?: string | null;
  settings_open: boolean;
  active_settings_tab?: string | null;
  overview_open?: boolean;
  right_sidebar_open: boolean;
  right_sidebar_tab?: string | null;
  right_sidebar_tabs?: RemoteMirroredTab[] | null;
  right_sidebar_active_tab_id?: string | null;
  review_scope?: "agent_edits" | "uncommitted" | null;
  review_selected_file?: string | null;
  remote_browser_url?: string | null;
  auto_approve?: boolean;
  selected_model_by_mode?: Record<SessionMode, unknown>;
  origin: "host" | "client";
  seq: number;
}

/** High-frequency fire-and-forget UI interaction streamed over the P2P DataChannel. */
export interface RemoteLiveEvent {
  kind:
    | "draft_text"
    | "popover"
    | "sidebar_search"
    | "focus_composer"
    | "click"
    | "right_tab"
    | "scroll"
    | "explorer_open"
    | "review_select"
    | "browser_frame"
    | "browser_input";
  text?: string | null;
  target?: string | null;
  value?: unknown;
  origin: "host" | "client";
}

/** Host descriptor returned by `remote.host_info`. */
export interface RemoteHostInfo {
  device_id: string;
  peer_key: string;
  name: string;
  host: HostKind;
  os: string;
  version: string;
  workspace_dir?: string | null;
  allow_terminal_and_apps?: boolean;
}

/** Notification emitted on Mobile when the active P2P connection drops. */
export interface RemoteDisconnectedNotification {
  device_id: string | null;
  reason?: string;
}

/** Notification emitted on Desktop/VS Code/Chrome when a Mobile peer takes/releases control. */
export interface RemoteHostConnectionNotification {
  controlled: boolean;
  peer_name?: string | null;
}

/** Result returned by `remote.devices`. */
export interface RemoteDevicesResult {
  devices: RemoteDeviceInfo[];
}

/** Result returned by `remote.status`. */
export interface RemoteStatusResult {
  connected: boolean;
  device_id: string | null;
  device?: RemoteDeviceInfo | null;
  transport?: "webrtc";
  p2p_configured?: boolean;
}

/** Result returned by `remote.connect`. */
export interface RemoteConnectResult {
  connected: boolean;
  device_id: string;
  device: RemoteDeviceInfo;
}

/** Parameters accepted by `shell.open_settings`. */
export interface ShellOpenSettingsParams {
  tab?: SettingsTabId;
}

/** Result returned by `shell.open_settings`. */
export interface ShellOpenSettingsResult {
  opened_in_tab: boolean;
}

/** Result returned by `voice.start`. */
export interface VoiceStartResult {
  supported: boolean;
  engine?: string;
  reason?: string;
}

/** Result returned by `voice.stop`. */
export interface VoiceStopResult {
  stopped: boolean;
}

/** Unsolicited JSON-RPC 2.0 notification emitted on `"voice.event"`. */
export interface VoiceEventNotification {
  kind: "ready" | "interim" | "final" | "error" | "ended";
  text?: string;
  message?: string;
}

/** Inclusive line numbers and digest of exactly the lines returned by read_files. */
export interface ReadRange {
  start: number;
  end: number;
  sha256: string;
}
export interface FileOutcome {
  path: string;
  resolved_path?: string;
  operation: "read" | "edit" | "create" | "overwrite" | "append";
  status: "ok" | "partial" | "failed";
  diagnostic?: string;
  range?: ReadRange;
  before?: string;
  after?: string;
}
