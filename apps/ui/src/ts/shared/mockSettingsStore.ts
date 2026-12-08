/**
 * In-memory Settings, Providers, Permissions, Channels, and Markdown Memory store
 * for `?mock=1` (`mockTransport.ts`).
 *
 * Why this lives in its own module:
 * - Keeps `mockTransport.ts` modular and well under ~1,000 lines while letting
 *   Settings panels read/write `config.json`, `profile.json`, `permissions.json`,
 *   `channels.json`, `mcp.json`, `cron.json`, and `memory/{owner|guest}/*.md`
 *   using the exact JSON-RPC 2.0 contracts defined in `docs/RPC-AND-TRANSPORTS.md`.
 */

import type {
  AppConfig,
  ChannelConnectorConfig,
  ChannelId,
  ChannelsConfig,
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
  SessionRole,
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

function createDefaultChannelConnector(id: ChannelId): ChannelConnectorConfig {
  return {
    id,
    enabled: false,
    owner_allowlist: id === "whatsapp" ? ["+919876543210"] : id === "telegram" ? ["123456789"] : [],
    workspace_dir: "~/.operon/workspace",
    session_data_dir: id === "whatsapp" ? "~/.operon/sessions/whatsapp/.auth" : "",
    bot_token: "",
    app_token: "",
    app_id: "",
    app_secret: "",
    guild_id: "",
    domain: "feishu",
  };
}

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
      owner_default_dir: "~/.operon/workspace",
      guest_default_dir: null,
    },
    sync: {
      drive_enabled: true,
      max_media_sync_bytes: 10485760,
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
    profiles: {
      owner: {
        tools_enabled: true,
        allowed_directories: ["~/.operon/workspace", "D:\\Operon"],
        fs_tools: {
          mode: "custom",
          read_files: "allow",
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
          },
        },
      },
      guest: {
        tools_enabled: false,
        allowed_directories: [],
        fs_tools: {
          mode: "custom",
          read_files: "allow",
          write_file: "deny",
          edit_file: "deny",
          grep_search: "allow",
          glob_search: "allow",
          list_dir: "allow",
          view_media: "deny",
        },
        global_tools: {
          mode: "custom",
          web_search: "allow",
          web_fetch: "allow",
          run_command: "deny",
          subagent: "deny",
          memory_search: "deny",
          memory_read: "deny",
          memory_write: "deny",
          memory_edit: "deny",
          memory_list: "deny",
          memory_delete: "deny",
        },
        mcp_tools: {
          servers: {
            mcp_github: {
              mode: "deny_all",
              search_issues: "deny",
              create_issue: "deny",
              delete_repo: "deny",
            },
            mcp_calendar: {
              mode: "deny_all",
              list_events: "deny",
              create_event: "deny",
            },
          },
        },
      },
    },
  };
}

function createInitialChannelsConfig(): ChannelsConfig {
  return {
    version: 1,
    whatsapp: createDefaultChannelConnector("whatsapp"),
    telegram: createDefaultChannelConnector("telegram"),
    discord: createDefaultChannelConnector("discord"),
    slack: createDefaultChannelConnector("slack"),
    feishu: createDefaultChannelConnector("feishu"),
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
        role: "owner",
        prompt: "Summarize top engineering updates and calendar priorities.",
        delivery: {
          channel: "telegram",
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

function createInitialMemoryFiles(): Record<SessionRole, Map<string, StoredMemoryRecord>> {
  const now = "2026-12-01T16:30:00Z";
  return {
    owner: new Map<string, StoredMemoryRecord>([
      [
        "SOUL.md",
        {
          content:
            "# Operon Owner Persona\n\n- Be direct, concise, and verification-driven.\n- Prefer zero-framework TypeScript and clean Rust modules.\n",
          updated_at: now,
          protected: true,
        },
      ],
      [
        "MEMORY.md",
        {
          content:
            "# Persistent Owner Memory\n\n- Primary monorepo: `D:\\Operon`\n- Default monospace font: `KodeMono`\n",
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
    ]),
    guest: new Map<string, StoredMemoryRecord>([
      [
        "SOUL.md",
        {
          content:
            "# Operon Guest Persona\n\n- Be polite, helpful, and strictly respect Owner-configured boundaries.\n",
          updated_at: now,
          protected: true,
        },
      ],
      [
        "MEMORY.md",
        {
          content:
            "# Persistent Guest Memory\n\n- Only store non-sensitive scheduling and inquiry context.\n",
          updated_at: now,
          protected: true,
        },
      ],
    ]),
  };
}

function isValidMemoryFilename(filename: string): boolean {
  if (!filename || filename.includes("..") || filename.includes("/") || filename.includes("\\")) {
    return false;
  }
  return filename.endsWith(".md") && filename.length > 3;
}

/**
 * Stateful in-memory handler for all Settings, Provider Discovery, Channels,
 * and Role-Isolated Memory RPCs inside `mockTransport.ts`.
 */
export class MockSettingsStore {
  private appConfig: AppConfig = createInitialAppConfig();
  private profileConfig: ProfileConfig;
  private permissionsConfig: PermissionsConfig = createInitialPermissionsConfig();
  private channelsConfig: ChannelsConfig = createInitialChannelsConfig();
  private mcpConfig: McpConfig = createInitialMcpConfig();
  private cronConfig: CronConfig = createInitialCronConfig();
  private readonly memoryFiles = createInitialMemoryFiles();

  constructor(private readonly ctx: MockSettingsContext) {
    this.profileConfig = createInitialProfileConfig(ctx.getProviderDefaults());
  }

  /** Appends a canonicalized directory to Owner's allowlist when `allow_and_add` runs. */
  public addOwnerAllowedDirectory(dirPath: string): void {
    const trimmed = dirPath.trim();
    if (!trimmed) {
      return;
    }
    const list = this.permissionsConfig.profiles.owner.allowed_directories;
    if (!list.includes(trimmed)) {
      list.push(trimmed);
      this.ctx.emitStorageChanged(["~/.operon/config/permissions.json"], ["config"]);
    }
  }

  public getBundle(): SettingsBundle {
    const profileSnapshot = structuredClone(this.profileConfig);
    profileSnapshot.google_account = this.ctx.getSignedInAccount();
    return {
      app: structuredClone(this.appConfig),
      profile_redacted: profileSnapshot,
      permissions: structuredClone(this.permissionsConfig),
      channels: structuredClone(this.channelsConfig),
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

      case "settings.save_channels": {
        const nextChannels = params.channels as ChannelsConfig | undefined;
        if (!nextChannels || typeof nextChannels !== "object" || nextChannels.version !== 1) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.save_channels" },
          };
        }
        this.channelsConfig = structuredClone(nextChannels);
        this.ctx.emitStorageChanged(["~/.operon/config/channels.json"], ["config"]);
        return {
          handled: true,
          result: { ok: true, channels: structuredClone(this.channelsConfig) },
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
        this.ctx.emitStorageChanged(["~/.operon/config/mcp.json"], ["config"]);
        return { handled: true, result: { ok: true, mcp: structuredClone(this.mcpConfig) } };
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

      case "settings.memory_list": {
        const role = params.role === "guest" ? "guest" : "owner";
        const bucket = this.memoryFiles[role];
        const files: MemoryFileEntry[] = [];
        for (const [filename, rec] of bucket.entries()) {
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
        return { handled: true, result: { role, files } };
      }

      case "settings.memory_read": {
        const role = params.role === "guest" ? "guest" : "owner";
        const filename = typeof params.filename === "string" ? params.filename.trim() : "";
        if (!isValidMemoryFilename(filename)) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid memory filename" },
          };
        }
        const rec = this.memoryFiles[role].get(filename);
        if (!rec) {
          return {
            handled: true,
            error: { code: -32602, message: `Memory file not found: ${filename}` },
          };
        }
        const payload: MemoryFileContent = {
          role,
          filename,
          content: rec.content,
          protected: rec.protected,
        };
        return { handled: true, result: payload };
      }

      case "settings.memory_write": {
        const role = params.role === "guest" ? "guest" : "owner";
        const filename = typeof params.filename === "string" ? params.filename.trim() : "";
        const content = typeof params.content === "string" ? params.content : null;
        if (!isValidMemoryFilename(filename) || content === null) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid params for settings.memory_write" },
          };
        }
        const existing = this.memoryFiles[role].get(filename);
        const now = new Date().toISOString();
        const isProtected =
          existing?.protected ?? (filename === "SOUL.md" || filename === "MEMORY.md");
        this.memoryFiles[role].set(filename, {
          content,
          updated_at: now,
          protected: isProtected,
        });
        this.ctx.emitStorageChanged([`~/.operon/memory/${role}/${filename}`], ["memory"]);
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
        const role = params.role === "guest" ? "guest" : "owner";
        const filename = typeof params.filename === "string" ? params.filename.trim() : "";
        if (!isValidMemoryFilename(filename)) {
          return {
            handled: true,
            error: { code: -32602, message: "Invalid memory filename" },
          };
        }
        const existing = this.memoryFiles[role].get(filename);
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
        this.memoryFiles[role].delete(filename);
        this.ctx.emitStorageChanged([`~/.operon/memory/${role}/${filename}`], ["memory"]);
        return { handled: true, result: { ok: true } };
      }

      case "channels.test": {
        const channelId = typeof params.channel === "string" ? params.channel.trim() : "";
        if (!channelId) {
          return {
            handled: true,
            error: { code: -32602, message: "channels.test requires channel id" },
          };
        }
        return {
          handled: true,
          result: {
            ok: true,
            message: `Mock ${channelId} bridge handshake succeeded.`,
          },
        };
      }

      case "channels.whatsapp_pair": {
        const mode = params.mode === "code" ? "code" : "qr";
        return {
          handled: true,
          result:
            mode === "code"
              ? { mode: "code", pairing_code: "OPRN-8429" }
              : {
                  mode: "qr",
                  qr_svg_data_uri:
                    "data:image/svg+xml;utf8," +
                    encodeURIComponent(
                      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120">` +
                        `<rect width="120" height="120" fill="#ffffff"/>` +
                        `<rect x="10" y="10" width="30" height="30" fill="#000000"/>` +
                        `<rect x="80" y="10" width="30" height="30" fill="#000000"/>` +
                        `<rect x="10" y="80" width="30" height="30" fill="#000000"/>` +
                        `<rect x="52" y="52" width="16" height="16" fill="#000000"/>` +
                        `</svg>`,
                    ),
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
