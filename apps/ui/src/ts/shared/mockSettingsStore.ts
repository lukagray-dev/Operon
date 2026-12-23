/**
 * In-memory Settings, Providers, Permissions, Connectors, and Markdown Memory store
 * for `?mock=1` (`mockTransport.ts`).
 *
 * Why this lives in its own module:
 * - Keeps `mockTransport.ts` modular and well under ~1,000 lines while letting
 *   Settings panels read/write `config.json`, `profile.json`, `permissions.json`,
 *   `mcp.json`, `cron.json`, and `memory/*.md`
 *   using the exact JSON-RPC 2.0 contracts defined in `docs/RPC-AND-TRANSPORTS.md`.
 */

import type {
  AppConfig,
  CronConfig,
  GoogleAccountProfile,
  McpConfig,
  MemoryFileContent,
  MemoryFileEntry,
  ModelCatalogEntry,
  PermissionsConfig,
  ProfileConfig,
  ProviderInfo,
  ProviderListDefaults,
  SettingsBundle,
  ToolGroupPolicy,
} from "./types.js";

/** Callback signatures supplied by `mockTransport.ts` for replies & watcher events. */
export interface MockSettingsContext {
  getSignedInAccount(): GoogleAccountProfile | null;
  getProviderCatalog(): ProviderInfo[];
  getProviderDefaults(): ProviderListDefaults;
  setProviderConfigured(providerId: string, configured: boolean): void;
  setProviderDefaults(defaults: ProviderListDefaults): void;
  emitStorageChanged(
    paths: string[],
    scopes: Array<"index" | "config" | "memory" | "session">,
  ): void;
}

/** Extended catalog models returned by `provider.discover` across all supported providers. */
const DISCOVERY_CATALOG_BY_PROVIDER: Record<string, ModelCatalogEntry[]> = {
  gemini: [
    {
      id: "gemini-4-hydrogen",
      label: "Gemini 4 Hydrogen",
      provider: "gemini",
      context_window: 200000,
      supports_vision: true,
      supports_reasoning: true,
    },
    {
      id: "gemini-2.5-pro",
      label: "Gemini 2.5 Pro",
      provider: "gemini",
      context_window: 1000000,
      supports_vision: true,
      supports_reasoning: true,
    },
    {
      id: "gemini-2.5-flash",
      label: "Gemini 2.5 Flash",
      provider: "gemini",
      context_window: 1000000,
      supports_vision: true,
      supports_reasoning: true,
    },
  ],
  anthropic: [
    {
      id: "claude-sonnet-5-5",
      label: "Sonnet 5.5",
      provider: "anthropic",
      context_window: 200000,
      supports_vision: true,
      supports_reasoning: true,
    },
    {
      id: "claude-sonnet-4-6",
      label: "Claude Sonnet 4.6",
      provider: "anthropic",
      context_window: 200000,
      supports_vision: true,
      supports_reasoning: true,
    },
  ],
  openai: [
    {
      id: "gpt-5.2",
      label: "GPT-5.2",
      provider: "openai",
      context_window: 400000,
      supports_vision: true,
      supports_reasoning: true,
    },
    {
      id: "o4-mini",
      label: "o4-mini",
      provider: "openai",
      context_window: 200000,
      supports_vision: true,
      supports_reasoning: true,
    },
  ],
  openrouter: [
    {
      id: "deepseek/deepseek-r1",
      label: "DeepSeek R1",
      provider: "openrouter",
      context_window: 128000,
      supports_vision: false,
      supports_reasoning: true,
    },
    {
      id: "qwen/qwen3-coder",
      label: "Qwen3 Coder",
      provider: "openrouter",
      context_window: 262144,
      supports_vision: false,
      supports_reasoning: true,
    },
  ],
  groq: [
    {
      id: "llama-3.3-70b-versatile",
      label: "Llama 3.3 70B",
      provider: "groq",
      context_window: 131072,
      supports_vision: false,
      supports_reasoning: false,
    },
  ],
  deepseek: [
    {
      id: "deepseek-reasoner",
      label: "DeepSeek Reasoner",
      provider: "deepseek",
      context_window: 128000,
      supports_vision: false,
      supports_reasoning: true,
    },
    {
      id: "deepseek-chat",
      label: "DeepSeek Chat",
      provider: "deepseek",
      context_window: 128000,
      supports_vision: false,
      supports_reasoning: false,
    },
  ],
  mistral: [
    {
      id: "mistral-large-latest",
      label: "Mistral Large",
      provider: "mistral",
      context_window: 128000,
      supports_vision: true,
      supports_reasoning: false,
    },
  ],
  moonshot: [
    {
      id: "kimi-k2-thinking",
      label: "Kimi K2 Thinking",
      provider: "moonshot",
      context_window: 256000,
      supports_vision: false,
      supports_reasoning: true,
    },
  ],
  qwen: [
    {
      id: "qwen-max",
      label: "Qwen Max",
      provider: "qwen",
      context_window: 128000,
      supports_vision: true,
      supports_reasoning: true,
    },
  ],
  nvidia: [
    {
      id: "nvidia/llama-3.1-nemotron-70b",
      label: "Nemotron 70B",
      provider: "nvidia",
      context_window: 131072,
      supports_vision: false,
      supports_reasoning: true,
    },
  ],
  huggingface: [
    {
      id: "Qwen/Qwen2.5-Coder-32B-Instruct",
      label: "Qwen 2.5 Coder 32B",
      provider: "huggingface",
      context_window: 32768,
      supports_vision: false,
      supports_reasoning: false,
    },
  ],
  ollama: [
    {
      id: "qwen3:8b",
      label: "Qwen3 8B (Local)",
      provider: "ollama",
      context_window: 32768,
      supports_vision: false,
      supports_reasoning: true,
    },
    {
      id: "llama3.2:latest",
      label: "Llama 3.2 (Local)",
      provider: "ollama",
      context_window: 128000,
      supports_vision: false,
      supports_reasoning: false,
    },
  ],
  custom: [
    {
      id: "custom-model",
      label: "Custom OpenAI-Compatible",
      provider: "custom",
      context_window: 128000,
      supports_vision: false,
      supports_reasoning: true,
    },
  ],
};

function createInitialAppConfig(): AppConfig {
  return {
    version: 1,
    ui: {
      mono_font: "KodeMono",
      assistant_font: "Literata",
      ui_font: "OpenSans",
      code_block_theme: "github-dark",
      show_line_numbers: true,
      highlight_inline_code: true,
      table_theme: "github-dark",
      thinking_orb_style: "composing",
      orb_speed_multiplier: 3.0,
      show_live_orb: true,
    },
    workspace: {
      default_dir: "~/.operon/workspace",
    },
    sync: {
      drive_enabled: true,
      max_media_sync_bytes: 10485760,
      google_client_id: "",
      google_client_secret: "",
      remote_enabled: true,
      remote_allow_terminal_and_apps: true,
      firebase_database_url: "",
    },
    behavior: {
      autostart_enabled: false,
      minimize_to_tray_enabled: false,
      start_minimized: false,
      close_button_action: 0,
      global_auto_approve_default: false,
      auto_scroll_stream: true,
      notify_on_permission_request: true,
      notify_on_response_complete: false,
      auto_collapse_reasoning_tools: false,
      auto_update_checks: true,
      telemetry_enabled: false,
      compaction_threshold_ratio: 0.95,
    },
    browser: {
      open_links_in: "builtin",
      agent_browser_target: "builtin",
      search_engine: "google",
      custom_search_url: "",
      home_url: "https://www.google.com/",
      ask_download_location: true,
      default_download_dir: "",
      popup_policy: "block_notify",
      persistent_profile: true,
      devtools_enabled: false,
      headless_browser: false,
    },
  };
}

function createInitialProfileConfig(defaults: ProviderListDefaults): ProfileConfig {
  return {
    version: 1,
    google_account: null,
    providers: {
      gemini: {
        api_key: "AIzaSyMockGeminiKey0000000000000001",
        base_url: "https://generativelanguage.googleapis.com",
        enabled: true,
      },
      anthropic: {
        api_key: "sk-ant-mock-0000000000000000000001",
        base_url: "https://api.anthropic.com",
        enabled: true,
      },
      openai: {
        api_key: "sk-mock-00000000000000000000000001",
        base_url: "https://api.openai.com/v1",
        enabled: true,
      },
      openrouter: {
        api_key: "",
        base_url: "https://openrouter.ai/api/v1",
        enabled: false,
      },
      groq: {
        api_key: "",
        base_url: "https://api.groq.com/openai/v1",
        enabled: false,
      },
      deepseek: {
        api_key: "",
        base_url: "https://api.deepseek.com/v1",
        enabled: false,
      },
      mistral: {
        api_key: "",
        base_url: "https://api.mistral.ai/v1",
        enabled: false,
      },
      moonshot: {
        api_key: "",
        base_url: "https://api.moonshot.cn/v1",
        enabled: false,
      },
      qwen: {
        api_key: "",
        base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        enabled: false,
      },
      nvidia: {
        api_key: "",
        base_url: "https://integrate.api.nvidia.com/v1",
        enabled: false,
      },
      huggingface: {
        api_key: "",
        base_url: "https://api-inference.huggingface.co/v1",
        enabled: false,
      },
      ollama: {
        api_key: "",
        base_url: "http://localhost:11434/v1",
        enabled: false,
      },
      custom: {
        api_key: "",
        base_url: "",
        enabled: false,
      },
    },
    defaults: { ...defaults },
    autofill: {
      full_name: "Alex Mercer",
      email: "alex.mercer@operon.dev",
      phone: "+1 415 555 0142",
      location: "San Francisco, CA",
      links: {
        github: "https://github.com/operon-user",
        linkedin: "https://linkedin.com/in/operon-user",
        portfolio: "https://operon.dev",
      },
      custom_fields: {
        timezone: "America/Los_Angeles",
      },
    },
  };
}

function createInitialPermissionsConfig(): PermissionsConfig {
  return {
    version: 1,
    tools_enabled: true,
    allowed_directories: ["~/.operon/workspace", "D:\\Operon"],
    fs_tools: {
      mode: "custom",
      read_file: "allow",
      write_file: "allow",
      edit_file: "ask",
      grep_search: "allow",
      glob_search: "allow",
      list_dir: "allow",
      view_media: "allow",
    },
    global_tools: {
      mode: "custom",
      web_search: "allow",
      web_fetch: "allow",
      run_command: "ask",
      manage_task: "ask",
      subagent: "allow",
      memory_search: "allow",
      memory_read: "allow",
      memory_write: "allow",
      memory_edit: "ask",
      memory_list: "allow",
      memory_delete: "deny",
    },
    browser_tools: {
      mode: "custom",
      browser_tabs: "allow",
      browser_navigate: "ask",
      browser_snapshot: "allow",
      browser_click: "ask",
      browser_fill: "ask",
      browser_scroll: "allow",
    },
    mcp_tools: {
      servers: {
        mcp_github: {
          mode: "custom",
          search_issues: "allow",
          create_issue: "ask",
          delete_repo: "deny",
        },
        mcp_calendar: {
          mode: "custom",
          list_events: "allow",
          create_event: "ask",
        },
        mcp_telegram: {
          mode: "ask_all",
          send_message: "ask",
          list_chats: "allow",
        },
      },
    },
  };
}

function createInitialMcpConfig(): McpConfig {
  return {
    version: 1,
    servers: {
      mcp_github: {
        enabled: true,
        transport: "stdio",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-github"],
      },
      mcp_calendar: {
        enabled: false,
        transport: "http",
        url: "http://localhost:3333/mcp",
        presentation: { icon: "https://calendar.example.com/icon.svg" },
      },
      mcp_telegram: {
        enabled: false,
        transport: "stdio",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-telegram"],
        env: {
          TELEGRAM_BOT_TOKEN: "",
        },
        inbound: {
          enabled: true,
          allowlist: ["123456789"],
          workspace_dir: "~/.operon/workspace",
        },
      },
    },
  };
}

function createInitialCronConfig(): CronConfig {
  return {
    version: 1,
    jobs: [
      {
        id: "cron_morning_brief",
        name: "Morning Research & Inbox Brief",
        enabled: true,
        schedule: "0 8 * * *",
        mode: "work",
        prompt: "Summarize top engineering updates and calendar priorities.",
        delivery: {
          connector_id: "mcp_telegram",
          target_id: "123456789",
        },
        last_run_at: "2026-12-01T08:00:02Z",
        last_status: "ok",
      },
    ],
  };
}

interface StoredMemoryRecord {
  content: string;
  updated_at: string;
  protected: boolean;
}

function createInitialMemoryFiles(): Map<string, StoredMemoryRecord> {
  const now = "2026-12-01T16:30:00Z";
  return new Map<string, StoredMemoryRecord>([
    [
      "SOUL.md",
      {
        content:
          "# Operon Persona\n\n- Be direct, concise, and verification-driven.\n- Prefer zero-framework TypeScript and clean Rust modules.\n",
        updated_at: now,
        protected: true,
      },
    ],
    [
      "MEMORY.md",
      {
        content:
          "# Persistent Memory\n\n- Primary monorepo: `D:\\Operon`\n- Default monospace font: `KodeMono`\n",
        updated_at: now,
        protected: true,
      },
    ],
    [
      "project-operon.md",
      {
        content:
          "# Operon Notes\n\n- All four surfaces (`desktop`, `mobile`, `vscode`, `chrome`) share `apps/ui/dist/`.\n",
        updated_at: now,
        protected: false,
      },
    ],
  ]);
}

function isValidMemoryFilename(filename: string): boolean {
  if (!filename || filename.includes("..") || filename.includes("/") || filename.includes("\\")) {
    return false;
  }
  return filename.endsWith(".md") && filename.length > 3;
}

/**
 * Stateful in-memory handler for all Settings, Provider Discovery, MCP Connectors,
 * and Markdown Memory RPCs inside `mockTransport.ts`.
 */
export class MockSettingsStore {
  private signedInMcpServers = new Set<string>();
  private appConfig: AppConfig = createInitialAppConfig();
  private profileConfig: ProfileConfig;
  private permissionsConfig: PermissionsConfig = createInitialPermissionsConfig();
  private mcpConfig: McpConfig = createInitialMcpConfig();
  private cronConfig: CronConfig = createInitialCronConfig();
  private readonly memoryFiles = createInitialMemoryFiles();

  constructor(private readonly ctx: MockSettingsContext) {
    this.profileConfig = createInitialProfileConfig(ctx.getProviderDefaults());
  }

  /** Appends a canonicalized directory to `allowed_directories` when `allow_and_add` runs. */
  public addOwnerAllowedDirectory(dirPath: string): void {
    const trimmed = dirPath.trim();
    if (!trimmed) {
      return;
    }
    const list = this.permissionsConfig.allowed_directories;
    if (!list.includes(trimmed)) {
      list.push(trimmed);
      this.ctx.emitStorageChanged(["~/.operon/config/permissions.json"], ["config"]);
    }
  }

  public getAllowedDirectories(): string[] {
    return [...this.permissionsConfig.allowed_directories];
  }

  public getBundle(): SettingsBundle {
    const profileSnapshot = structuredClone(this.profileConfig);
    profileSnapshot.google_account = this.ctx.getSignedInAccount();
    return {
      app: structuredClone(this.appConfig),
      profile_redacted: profileSnapshot,
      permissions: structuredClone(this.permissionsConfig),
      mcp: structuredClone(this.mcpConfig),
      cron: structuredClone(this.cronConfig),
    };
  }

  public handleRpc(
    method: string,
    params: Record<string, unknown>,
  ):
    | { handled: true; result?: unknown; error?: { code: number; message: string } }
    | { handled: false } {
    switch (method) {
      case "settings.get":
        return { handled: true, result: this.getBundle() };

      case "settings.save_app": {
        const nextApp = params.app as AppConfig | undefined;
        if (!nextApp || typeof nextApp !== "object" || nextApp.version !== 1) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.save_app" },
          };
        }
        this.appConfig = structuredClone(nextApp);
        this.ctx.emitStorageChanged(["~/.operon/config/config.json"], ["config"]);
        return { handled: true, result: { ok: true, app: structuredClone(this.appConfig) } };
      }

      case "settings.save_profile": {
        const nextProfile = params.profile as ProfileConfig | undefined;
        if (!nextProfile || typeof nextProfile !== "object" || nextProfile.version !== 1) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.save_profile" },
          };
        }
        this.profileConfig = structuredClone(nextProfile);
        // Keep top-level provider catalog & mode defaults synchronized with saved BYOK profile.
        for (const [providerId, cfg] of Object.entries(this.profileConfig.providers)) {
          const isConfigured = Boolean(
            cfg.enabled && (cfg.api_key.trim().length > 0 || providerId === "ollama"),
          );
          this.ctx.setProviderConfigured(providerId, isConfigured);
        }
        this.ctx.setProviderDefaults(this.profileConfig.defaults);
        this.ctx.emitStorageChanged(["~/.operon/config/profile.json"], ["config"]);
        return {
          handled: true,
          result: { ok: true, profile_redacted: this.getBundle().profile_redacted },
        };
      }

      case "settings.save_permissions": {
        const nextPerm = params.permissions as PermissionsConfig | undefined;
        if (!nextPerm || typeof nextPerm !== "object" || nextPerm.version !== 1) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.save_permissions" },
          };
        }
        this.permissionsConfig = structuredClone(nextPerm);
        this.ctx.emitStorageChanged(["~/.operon/config/permissions.json"], ["config"]);
        return {
          handled: true,
          result: { ok: true, permissions: structuredClone(this.permissionsConfig) },
        };
      }

      case "settings.save_mcp": {
        const nextMcp = params.mcp as McpConfig | undefined;
        if (!nextMcp || typeof nextMcp !== "object" || nextMcp.version !== 1) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.save_mcp" },
          };
        }
        this.mcpConfig = structuredClone(nextMcp);
        // Ensure newly added servers are initialized in `permissions.mcp_tools.servers`
        // with `ask_all`, and removed servers are cleaned up.
        const existingServers = this.permissionsConfig.mcp_tools.servers;
        for (const serverId of Object.keys(this.mcpConfig.servers)) {
          if (!existingServers[serverId]) {
            existingServers[serverId] = { mode: "ask_all" };
          }
        }
        for (const serverId of Object.keys(existingServers)) {
          if (!this.mcpConfig.servers[serverId]) {
            delete existingServers[serverId];
          }
        }
        this.ctx.emitStorageChanged(
          ["~/.operon/config/mcp.json", "~/.operon/config/permissions.json"],
          ["config"],
        );
        return { handled: true, result: { ok: true, mcp: structuredClone(this.mcpConfig) } };
      }

      case "cron.preview":
        return {
          handled: true,
          result: { next_run_at: new Date(Date.now() + 3600_000).toISOString() },
        };

      case "cron.list": {
        return {
          handled: true,
          result: {
            jobs: this.cronConfig.jobs.map((job) => ({ ...job, next_run_at: null })),
          },
        };
      }

      case "cron.create":
      case "cron.edit": {
        const name = typeof params.name === "string" ? params.name.trim() : "";
        const prompt = typeof params.prompt === "string" ? params.prompt.trim() : "";
        const schedule = typeof params.schedule === "string" ? params.schedule.trim() : "";
        const timezone = typeof params.timezone === "string" ? params.timezone : "";
        if (!name || !prompt || !timezone || schedule.split(/\s+/).length !== 5) {
          return { handled: true, error: { code: -32602, message: "Invalid scheduled task" } };
        }
        const existing = this.cronConfig.jobs.find((job) => job.id === params.id);
        if (method === "cron.edit" && !existing) {
          return { handled: true, error: { code: -32602, message: "Scheduled task not found" } };
        }
        const job: CronConfig["jobs"][number] = {
          id: existing?.id ?? "cron_mock_" + crypto.randomUUID(),
          name,
          prompt,
          schedule,
          timezone,
          mode: "work",
          enabled: params.enabled !== false,
          workspace_dir: typeof params.workspace_dir === "string" ? params.workspace_dir : null,
          delivery: (params.delivery as CronConfig["jobs"][number]["delivery"]) ?? null,
          last_run_at: existing?.last_run_at ?? null,
          last_status: existing?.last_status ?? null,
          last_session_id: existing?.last_session_id ?? null,
          model_selection:
            (params.model_selection as CronConfig["jobs"][number]["model_selection"]) ?? null,
        };
        if (existing) Object.assign(existing, job);
        else this.cronConfig.jobs.push(job);
        return { handled: true, result: { job } };
      }

      case "cron.delete": {
        const index = this.cronConfig.jobs.findIndex((job) => job.id === params.id);
        if (index < 0) {
          return { handled: true, error: { code: -32602, message: "Scheduled task not found" } };
        }
        this.cronConfig.jobs.splice(index, 1);
        return { handled: true, result: { ok: true } };
      }

      case "settings.save_cron": {
        const nextCron = params.cron as CronConfig | undefined;
        if (!nextCron || typeof nextCron !== "object" || nextCron.version !== 1) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.save_cron" },
          };
        }
        this.cronConfig = structuredClone(nextCron);
        this.ctx.emitStorageChanged(["~/.operon/config/cron.json"], ["config"]);
        return { handled: true, result: { ok: true, cron: structuredClone(this.cronConfig) } };
      }

      case "provider.discover": {
        const providerId = typeof params.provider_id === "string" ? params.provider_id.trim() : "";
        const apiKey = typeof params.api_key === "string" ? params.api_key.trim() : "";
        const baseUrl = typeof params.base_url === "string" ? params.base_url.trim() : "";
        if (!providerId) {
          return {
            handled: true,
            error: { code: -32602, message: "provider.discover requires provider_id" },
          };
        }
        const requiresKey = providerId !== "ollama" && providerId !== "custom";
        if (requiresKey && apiKey.length < 4 && !baseUrl) {
          return {
            handled: true,
            result: { provider_id: providerId, models: [] },
          };
        }
        const discovered =
          DISCOVERY_CATALOG_BY_PROVIDER[providerId] ?? DISCOVERY_CATALOG_BY_PROVIDER.custom;
        return {
          handled: true,
          result: {
            provider_id: providerId,
            models: discovered.map((m) => ({ ...m, provider: providerId })),
          },
        };
      }

      case "provider.model_metadata": {
        const providerId = typeof params.provider_id === "string" ? params.provider_id.trim() : "";
        const modelId = typeof params.model_id === "string" ? params.model_id.trim() : "";
        if (!providerId || !modelId) {
          return {
            handled: true,
            error: {
              code: -32602,
              message: "provider.model_metadata requires provider_id and model_id",
            },
          };
        }
        const candidates =
          DISCOVERY_CATALOG_BY_PROVIDER[providerId] ?? DISCOVERY_CATALOG_BY_PROVIDER.custom;
        const match = candidates.find((m) => m.id === modelId) ?? candidates[0];
        return {
          handled: true,
          result: {
            provider_id: providerId,
            model_id: modelId,
            context_window: match?.context_window ?? 128_000,
            max_output_tokens: 8192,
            supports_vision: match?.supports_vision ?? false,
            supports_video: false,
            supports_reasoning: match?.supports_reasoning ?? false,
          },
        };
      }

      case "settings.memory_list": {
        const files: MemoryFileEntry[] = [];
        for (const [filename, rec] of this.memoryFiles.entries()) {
          files.push({
            filename,
            size_bytes: new TextEncoder().encode(rec.content).byteLength,
            updated_at: rec.updated_at,
            protected: rec.protected,
          });
        }
        files.sort((a, b) => {
          if (a.protected !== b.protected) return a.protected ? -1 : 1;
          return a.filename.localeCompare(b.filename);
        });
        return { handled: true, result: { files } };
      }

      case "settings.memory_read": {
        const filename = typeof params.filename === "string" ? params.filename.trim() : "";
        if (!isValidMemoryFilename(filename)) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid memory filename" },
          };
        }
        const rec = this.memoryFiles.get(filename);
        if (!rec) {
          return {
            handled: true,
            error: { code: -32602, message: `Memory file not found: ${filename}` },
          };
        }
        const payload: MemoryFileContent = {
          filename,
          content: rec.content,
          protected: rec.protected,
        };
        return { handled: true, result: payload };
      }

      case "settings.memory_write": {
        const filename = typeof params.filename === "string" ? params.filename.trim() : "";
        const content = typeof params.content === "string" ? params.content : null;
        if (!isValidMemoryFilename(filename) || content === null) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.memory_write" },
          };
        }
        const existing = this.memoryFiles.get(filename);
        const now = new Date().toISOString();
        const isProtected =
          existing?.protected ?? (filename === "SOUL.md" || filename === "MEMORY.md");
        this.memoryFiles.set(filename, {
          content,
          updated_at: now,
          protected: isProtected,
        });
        this.ctx.emitStorageChanged([`~/.operon/memory/${filename}`], ["memory"]);
        return {
          handled: true,
          result: {
            ok: true,
            file: {
              filename,
              size_bytes: new TextEncoder().encode(content).byteLength,
              updated_at: now,
              protected: isProtected,
            },
          },
        };
      }

      case "settings.memory_delete": {
        const filename = typeof params.filename === "string" ? params.filename.trim() : "";
        if (!isValidMemoryFilename(filename)) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid memory filename" },
          };
        }
        const existing = this.memoryFiles.get(filename);
        if (!existing) {
          return {
            handled: true,
            error: { code: -32602, message: `Memory file not found: ${filename}` },
          };
        }
        if (existing.protected) {
          return {
            handled: true,
            error: { code: -32001, message: `${filename} is protected and cannot be deleted` },
          };
        }
        this.memoryFiles.delete(filename);
        this.ctx.emitStorageChanged([`~/.operon/memory/${filename}`], ["memory"]);
        return { handled: true, result: { ok: true } };
      }

      case "mcp.marketplace": {
        const saved = this.mcpConfig.marketplaces?.find(
          (entry) => entry.source === params.source && entry.ref === params.ref,
        );
        if (!saved) {
          return {
            handled: true,
            error: { code: -32602, message: "Save this marketplace before browsing it." },
          };
        }
        if (params.plugin) {
          return {
            handled: true,
            result: {
              servers: [
                {
                  name: "example-marketplace/external",
                  title: "External reference",
                  description: "Search external reference material.",
                  remotes: [
                    {
                      type: "streamable-http",
                      url: "https://external.example.com/mcp",
                      headers: [],
                    },
                  ],
                  packages: [],
                },
              ],
              next_cursor: null,
            },
          };
        }
        return {
          handled: true,
          result: {
            servers: [
              {
                name: "example-marketplace/reference",
                title: "Reference",
                marketplace: "Example marketplace",
                description: "Browse project reference material.",
                remotes: [
                  {
                    type: "streamable-http",
                    url: "https://reference.example.com/mcp",
                    headers: [],
                  },
                ],
                packages: [],
              },
              {
                name: "example-marketplace/workflow",
                title: "Workflow Skills",
                description: "A skills-only plugin.",
                remotes: [],
                packages: [],
                setup: "No bundled MCP configuration",
              },
              {
                name: "example-marketplace/external",
                title: "External reference",
                description: "Search external reference material.",
                remotes: [],
                packages: [],
                external_git: "https://example.com/plugins.git",
              },
            ],
            next_cursor: null,
          },
        };
      }
      case "mcp.browse": {
        // Mock previews exercise pagination without calling external registries.
        const isOhub =
          typeof params.registry_url !== "string" || params.registry_url.includes("O-Hub");
        const fixtures = [
          {
            name: "example/calendar",
            title: "Calendar",
            description: "Look up calendar events.",
            ...(isOhub ? { health: "healthy" } : {}),
            remotes: [
              { type: "streamable-http", url: "https://calendar.example.com/mcp", headers: [] },
            ],
            packages: [],
          },
          {
            name: "example/documents",
            title: "Documents",
            description: "Search a document library.",
            version: "1.2.0",
            website: "https://documents.example.com/",
            icon: "https://documents.example.com/icon.svg",
            remotes: [
              {
                type: "streamable-http",
                url: "https://documents.example.com/mcp",
                headers: [{ name: "Authorization", required: true }],
              },
            ],
            packages: [],
          },
          {
            name: "example/files",
            title: "Files",
            description: "Work with files on a local machine.",
            remotes: [],
            packages: [
              {
                registry_type: "npm",
                identifier: "@example/files",
                version: "1.0.0",
                installable: true,
              },
            ],
          },
        ];
        const search = typeof params.search === "string" ? params.search.trim().toLowerCase() : "";
        const matching = fixtures.filter((entry) => entry.name.includes(search));
        const offset = params.cursor === "mock-second-page" ? 2 : 0;
        return {
          handled: true,
          result: {
            servers: matching.slice(offset, offset + 2),
            next_cursor: offset + 2 < matching.length ? "mock-second-page" : null,
          },
        };
      }
      case "mcp.icon": {
        // Exercise the same image data path without requests to the example hosts.
        const artwork =
          '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="4" y="3" width="24" height="26" rx="5" fill="#4169e1"/><path d="M10 11h12M10 16h12M10 21h8" stroke="#fff" stroke-width="2"/></svg>';
        const data =
          typeof params.url === "string" && params.url.endsWith("/icon.svg")
            ? `data:image/svg+xml;base64,${btoa(artwork)}`
            : null;
        return { handled: true, result: { data } };
      }
      case "mcp.install_npm":
      case "mcp.import_archive": {
        // Browser previews simulate the profile update. Archive validation and
        // package downloading belong to the daemon and are covered there.
        const base = method === "mcp.install_npm" ? "example_files" : "example_archive";
        let id = base;
        for (let suffix = 2; Object.hasOwn(this.mcpConfig.servers, id); suffix++)
          id = `${base}_${suffix}`;
        this.mcpConfig.servers[id] = {
          enabled: false,
          transport: "stdio",
          command: "node",
          args: ["fixture.js"],
        };
        this.ctx.emitStorageChanged(["~/.operon/config/mcp.json"], ["config"]);
        return { handled: true, result: { id, mcp: structuredClone(this.mcpConfig) } };
      }
      case "mcp.list":
        return {
          handled: true,
          result: {
            servers: this.permissionsConfig.tools_enabled
              ? Object.entries(this.mcpConfig.servers)
                  .filter(([, server]) => server.enabled)
                  .map(([server_id]) => ({ server_id, description: null }))
              : [],
          },
        };

      case "mcp.signin": {
        const id = typeof params.server_id === "string" ? params.server_id : "";
        if (this.mcpConfig.servers[id]?.transport !== "http") {
          return {
            handled: true,
            error: { code: -32602, message: "Save an HTTP connector before signing in." },
          };
        }
        this.signedInMcpServers.add(id);
        return { handled: true, result: { ok: true } };
      }
      case "mcp.test": {
        const serverId = typeof params.server_id === "string" ? params.server_id.trim() : "";
        if (!serverId || !this.mcpConfig.servers[serverId]) {
          return {
            handled: true,
            error: { code: -32602, message: "mcp.test requires a configured server_id" },
          };
        }
        if (
          this.mcpConfig.servers[serverId]?.url === "https://documents.example.com/mcp" &&
          !this.signedInMcpServers.has(serverId)
        ) {
          return {
            handled: true,
            result: {
              ok: false,
              server_id: serverId,
              tools: [],
              requires_sign_in: true,
              message: "Sign in to test this connector.",
            },
          };
        }
        const group = (this.permissionsConfig.mcp_tools.servers[serverId] ??= { mode: "ask_all" });
        const permTools = Object.keys(group).filter((k) => k !== "mode");
        const tools = permTools.length > 0 ? permTools : ["send_message", "list_items"];
        // Mirror the real probe's visible permission rows in browser previews.
        for (const tool of tools)
          group[tool] ??=
            group.mode === "allow_all" ? "allow" : group.mode === "ask_all" ? "ask" : "deny";
        return {
          handled: true,
          result: {
            ok: true,
            server_id: serverId,
            tools,
            permissions: structuredClone(this.permissionsConfig),
            message: `Connected to ${serverId} (${tools.length} tool(s) discovered).`,
          },
        };
      }

      case "shell.open_settings":
        // Standalone browser mock previews don't have a VS Code or Chrome tab API,
        // so return `opened_in_tab: false` to trigger the in-page modal fallback cleanly.
        return { handled: true, result: { opened_in_tab: false } };

      case "shell.pick_directory":
        // Browser mock previews cannot invoke native OS folder pickers directly;
        // returning `supported: false` triggers the Liquid Glass path prompt fallback.
        return { handled: true, result: { supported: false, path: null } };

      default:
        return { handled: false };
    }
  }
}

/** Helper exported for permission UI tests and default group synthesis. */
export function buildToolGroupWithMode(
  group: ToolGroupPolicy,
  nextMode: ToolGroupPolicy["mode"],
): ToolGroupPolicy {
  return { ...group, mode: nextMode };
}
