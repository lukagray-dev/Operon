/**
 * Shared reactive UI state store for cross-component coordination.
 *
 * Holds pure in-memory UI state (host defaults, sidebar visibility, right sidebar,
 * git diff, terminal drawer, active mode, maximize state, open menu, and Google auth)
 * with zero DOM dependencies so it remains 100% unit-testable in Node.
 */

import type {
  AppBrowserConfig,
  AppUiPreferences,
  AppViewKind,
  AssistantFontName,
  GoogleAccountProfile,
  HostKind,
  MonoFontName,
  ReasoningEffort,
  RemoteDeviceInfo,
  SessionMode,
  SettingsTabId,
  UiFontName,
} from "./types.js";

/** Active model & reasoning selection stored per mode (`research` vs `work`). */
export interface SelectedModelConfig {
  provider: string;
  model: string;
  modelLabel: string;
  reasoning: ReasoningEffort;
  contextWindowLimit: number;
}

/** Identifiers matching the five top-level Desktop titlebar menus (`data-menu="..."`). */
export type TitlebarMenuId = "file" | "view" | "mode" | "window" | "help";

/** Target sub-panels opened from the Summary Panel or Right Sidebar. */
export type RightSidebarTabId = "review" | "files" | "terminal" | "browser" | "side-chat";

/** Optional desktop layout preference for the Summary Panel (`auto` adapts to viewport width). */
export type SummaryPanelModeOverride = "auto" | "docked" | "floating";

/** Mobile Remote Cockpit pairing status held in shared UI state. */
export interface RemoteCockpitState {
  connected: boolean;
  deviceId: string | null;
  device: RemoteDeviceInfo | null;
  devices: RemoteDeviceInfo[];
}

/** Immutable snapshot of the shared UI state exposed to subscribers. */
export interface AppStateSnapshot {
  hostKind: HostKind;
  viewKind: AppViewKind;
  sidebarOpen: boolean;
  rightSidebarOpen: boolean;
  rightSidebarTab: RightSidebarTabId;
  overviewOpen: boolean;
  summaryPanelModeOverride: SummaryPanelModeOverride;
  gitDiffOpen: boolean;
  terminalOpen: boolean;
  settingsOpen: boolean;
  activeSettingsTab: SettingsTabId;
  libraryOpen: boolean;
  connectorsOpen: boolean;
  remotePageOpen: boolean;
  remoteControlled: boolean;
  activeMode: SessionMode;
  isMaximized: boolean;
  activeMenu: TitlebarMenuId | null;
  activeSessionId: string | null;
  activeWorkspaceDir: string | null;
  hostWorkspaceDir: string | null;
  activeBranchName: string | null;
  activeStreamingSessionId: string | null;
  autoApprove: boolean;
  globalAutoApproveDefault: boolean;
  autoScrollStream: boolean;
  autoCollapseReasoningTools: boolean;
  notifyOnPermissionRequest: boolean;
  notifyOnResponseComplete: boolean;
  autoUpdateChecks: boolean;
  compactionThresholdRatio: number;
  uiPreferences: AppUiPreferences;
  browserPreferences: AppBrowserConfig;
  selectedModelByMode: Record<SessionMode, SelectedModelConfig>;
  authAccount: GoogleAccountProfile | null;
  remoteStatus: RemoteCockpitState;
}

type StateChangeListener = (snapshot: AppStateSnapshot) => void;

const MONO_FONT_ATTR_BY_NAME: Record<MonoFontName, string> = {
  KodeMono: "kode-mono",
  "JetBrains Mono": "jetbrains-mono",
  "Fira Code": "fira-code",
};

const ASSISTANT_FONT_ATTR_BY_NAME: Record<AssistantFontName, string> = {
  Literata: "literata",
  Lora: "lora",
  Merriweather: "merriweather",
};

const UI_FONT_ATTR_BY_NAME: Record<UiFontName, string> = {
  OpenSans: "open-sans",
  Roboto: "roboto",
  Inter: "inter",
};

/**
 * Maps human-readable font names stored in `config/config.json` to lowercase
 * kebab-case `<html>` data attributes consumed by `css/shared/tokens.css`.
 */
export function resolveUiFontAttributes(
  ui: Pick<AppUiPreferences, "mono_font" | "assistant_font" | "ui_font">,
): {
  monoFont: string;
  assistantFont: string;
  uiFont: string;
} {
  return {
    monoFont: MONO_FONT_ATTR_BY_NAME[ui.mono_font] ?? "kode-mono",
    assistantFont: ASSISTANT_FONT_ATTR_BY_NAME[ui.assistant_font] ?? "literata",
    uiFont: UI_FONT_ATTR_BY_NAME[ui.ui_font] ?? "open-sans",
  };
}

/** Applies bundled font, code-theme, table-theme, and line-number attributes to `<html>`. */
export function applyUiPreferencesToDocument(ui: AppUiPreferences): void {
  if (typeof document === "undefined") {
    return;
  }
  const root = document.documentElement;
  const fontAttrs = resolveUiFontAttributes(ui);
  root.dataset.monoFont = fontAttrs.monoFont;
  root.dataset.assistantFont = fontAttrs.assistantFont;
  root.dataset.uiFont = fontAttrs.uiFont;
  root.dataset.codeTheme = ui.code_block_theme;
  root.dataset.tableTheme = ui.table_theme;
  root.dataset.lineNumbers = String(ui.show_line_numbers);
  root.dataset.inlineCode = String(ui.highlight_inline_code);
}

export function createDefaultUiPreferences(): AppUiPreferences {
  return {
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
  };
}

// Leave initial model identity and context window empty until `provider.list`
// (or manual user selection) resolves a real configured model, so offline or
// unconfigured launches never display hardcoded fake models or token limits.
function createDefaultSelectedModels(): Record<SessionMode, SelectedModelConfig> {
  return {
    research: {
      provider: "",
      model: "",
      modelLabel: "",
      reasoning: "medium",
      contextWindowLimit: 0,
    },
    work: {
      provider: "",
      model: "",
      modelLabel: "",
      reasoning: "high",
      contextWindowLimit: 0,
    },
  };
}

/** Default built-in & agent browser preferences matching Rust `AppBrowserConfig::default`. */
export function createDefaultBrowserConfig(): AppBrowserConfig {
  return {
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
  };
}

function createDefaultRemoteStatus(): RemoteCockpitState {
  return {
    connected: false,
    deviceId: null,
    device: null,
    devices: [],
  };
}

const DEFAULT_SNAPSHOT: AppStateSnapshot = {
  hostKind: "desktop",
  viewKind: "workspace",
  sidebarOpen: true,
  rightSidebarOpen: false,
  rightSidebarTab: "review",
  overviewOpen: false,
  summaryPanelModeOverride: "auto",
  gitDiffOpen: false,
  terminalOpen: false,
  settingsOpen: false,
  activeSettingsTab: "general",
  libraryOpen: false,
  connectorsOpen: false,
  remotePageOpen: false,
  remoteControlled: false,
  activeMode: "research",
  isMaximized: false,
  activeMenu: null,
  activeSessionId: null,
  activeWorkspaceDir: null,
  hostWorkspaceDir: null,
  activeBranchName: null,
  activeStreamingSessionId: null,
  autoApprove: false,
  globalAutoApproveDefault: false,
  autoScrollStream: true,
  autoCollapseReasoningTools: false,
  notifyOnPermissionRequest: true,
  notifyOnResponseComplete: true,
  autoUpdateChecks: true,
  compactionThresholdRatio: 0.95,
  uiPreferences: createDefaultUiPreferences(),
  browserPreferences: createDefaultBrowserConfig(),
  selectedModelByMode: createDefaultSelectedModels(),
  authAccount: null,
  remoteStatus: createDefaultRemoteStatus(),
};

/**
 * Returns the host whose capabilities & workspace are currently being operated.
 * On Mobile while connected over P2P WebRTC, this resolves to the remote host's kind
 * (`"desktop"`, `"vscode"`, or `"chrome"`); otherwise returns `snapshot.hostKind`.
 */
export function getEffectiveHostKind(snapshot: AppStateSnapshot): HostKind {
  if (snapshot.hostKind === "mobile" && snapshot.remoteStatus.connected) {
    return snapshot.remoteStatus.device?.host ?? "desktop";
  }
  return snapshot.hostKind;
}

/**
 * Resolves whether `host` can currently switch into `targetMode`.
 *
 * On Mobile, `Work` is completely unavailable unless actively connected to a
 * Desktop / VS Code / Chrome host over P2P WebRTC (`remoteStatus.connected`).
 */
export function canSwitchModeOnHost(
  host: HostKind,
  targetMode: SessionMode,
  isRemoteConnected = false,
): boolean {
  if (host === "mobile" && targetMode === "work" && !isRemoteConnected) {
    return false;
  }
  return true;
}

/** Computes initial surface-specific `sidebarOpen` and `activeMode` defaults. */
export function resolveHostDefaults(
  host: HostKind,
): Pick<AppStateSnapshot, "hostKind" | "sidebarOpen" | "activeMode"> {
  switch (host) {
    case "mobile":
      return { hostKind: host, sidebarOpen: false, activeMode: "research" };
    case "desktop":
      return { hostKind: host, sidebarOpen: true, activeMode: "research" };
    case "vscode":
    case "chrome":
      return { hostKind: host, sidebarOpen: false, activeMode: "work" };
  }
}

/**
 * Central state coordinator shared by `titlebar/`, `left-sidebar/`,
 * and upcoming surface panels (`right-sidebar`, `main-content`, `settings`).
 */
export class AppStateManager {
  private state: AppStateSnapshot = {
    ...DEFAULT_SNAPSHOT,
    uiPreferences: createDefaultUiPreferences(),
    selectedModelByMode: createDefaultSelectedModels(),
    remoteStatus: createDefaultRemoteStatus(),
  };
  private readonly listeners = new Set<StateChangeListener>();

  /** Applies surface-specific startup defaults (sidebar drawer state, mode & host workspace). */
  public initHostDefaults(
    host: HostKind,
    viewKind: AppViewKind = "workspace",
    initialSettingsTab?: SettingsTabId | null,
    hostWorkspaceDir?: string | null,
  ): void {
    const defaults = resolveHostDefaults(host);
    const normalizedHostWs = host === "vscode" ? hostWorkspaceDir?.trim() || null : null;
    const patch: Partial<AppStateSnapshot> = {
      ...defaults,
      viewKind,
      hostWorkspaceDir: normalizedHostWs,
      settingsOpen: viewKind === "settings",
      activeSettingsTab: initialSettingsTab ?? this.state.activeSettingsTab,
    };
    if (host === "vscode" || host === "chrome") {
      patch.overviewOpen = false;
    }
    if (host === "vscode") patch.rightSidebarTab = "side-chat";
    // When VS Code launches with a folder open and no active session yet, pre-bind the
    // draft composer to that project so direct prompts and top new-chat triggers target it.
    if (this.state.activeSessionId === null) {
      patch.activeWorkspaceDir =
        host === "vscode" && defaults.activeMode === "work" ? normalizedHostWs : null;
      if (!patch.activeWorkspaceDir) {
        patch.activeBranchName = null;
      }
    }
    this.update(patch);
  }

  public getViewKind(): AppViewKind {
    return this.state.viewKind;
  }

  /** Returns a shallow copy of the full state snapshot. */
  public getSnapshot(): AppStateSnapshot {
    return { ...this.state };
  }

  public getHostKind(): HostKind {
    return this.state.hostKind;
  }

  public getSidebarOpen(): boolean {
    return this.state.sidebarOpen;
  }

  public setSidebarOpen(open: boolean): void {
    this.update({ sidebarOpen: open });
  }

  public toggleSidebar(): boolean {
    const next = !this.state.sidebarOpen;
    this.update({ sidebarOpen: next });
    return next;
  }

  public getRightSidebarOpen(): boolean {
    return this.state.rightSidebarOpen;
  }

  public setRightSidebarOpen(open: boolean): void {
    this.update({ rightSidebarOpen: open });
  }

  public toggleRightSidebar(): boolean {
    const next = !this.state.rightSidebarOpen;
    this.update({ rightSidebarOpen: next });
    return next;
  }

  public getOverviewOpen(): boolean {
    return this.state.overviewOpen;
  }

  public setOverviewOpen(open: boolean): void {
    this.update({ overviewOpen: open });
  }

  public toggleOverview(): boolean {
    const next = !this.state.overviewOpen;
    this.update({ overviewOpen: next });
    return next;
  }

  public getRightSidebarTab(): RightSidebarTabId {
    return this.state.rightSidebarTab;
  }

  public setRightSidebarTab(tab: RightSidebarTabId): void {
    if (this.state.hostKind === "vscode" && tab !== "side-chat") return;
    this.update({ rightSidebarTab: tab });
  }

  /**
   * Routes a Summary Panel action (`Review`, `Files`, `Terminal`, `Side Chat`)
   * into the shared right-sidebar / panel state flags so `right-sidebar/` and
   * inline pre-wiring previews stay synchronized.
   */
  public openSummaryTarget(target: RightSidebarTabId): void {
    if (this.state.hostKind === "vscode" && target !== "side-chat") return;
    this.update({
      rightSidebarOpen: true,
      rightSidebarTab: target,
      gitDiffOpen: target === "review" ? true : this.state.gitDiffOpen,
      terminalOpen: target === "terminal" ? true : this.state.terminalOpen,
    });
  }

  public getSummaryPanelModeOverride(): SummaryPanelModeOverride {
    return this.state.summaryPanelModeOverride;
  }

  public setSummaryPanelModeOverride(mode: SummaryPanelModeOverride): void {
    this.update({ summaryPanelModeOverride: mode });
  }

  public getGitDiffOpen(): boolean {
    return this.state.gitDiffOpen;
  }

  public setGitDiffOpen(open: boolean): void {
    this.update({ gitDiffOpen: open });
  }

  public toggleGitDiff(): boolean {
    const next = !this.state.gitDiffOpen;
    this.update({ gitDiffOpen: next });
    return next;
  }

  public getTerminalOpen(): boolean {
    return this.state.terminalOpen;
  }

  public setTerminalOpen(open: boolean): void {
    this.update({ terminalOpen: open });
  }

  public toggleTerminal(): boolean {
    const next = !this.state.terminalOpen;
    this.update({ terminalOpen: next });
    return next;
  }

  public getSettingsOpen(): boolean {
    return this.state.settingsOpen;
  }

  public setSettingsOpen(open: boolean): void {
    this.update(open ? { settingsOpen: true, remotePageOpen: false } : { settingsOpen: false });
  }

  public openSettings(tab?: SettingsTabId): void {
    this.update({
      settingsOpen: true,
      remotePageOpen: false,
      activeSettingsTab: tab ?? this.state.activeSettingsTab,
    });
  }

  public getActiveSettingsTab(): SettingsTabId {
    return this.state.activeSettingsTab;
  }

  public setActiveSettingsTab(tab: SettingsTabId): void {
    this.update({ activeSettingsTab: tab });
  }

  public toggleSettings(): boolean {
    const next = !this.state.settingsOpen;
    this.update({ settingsOpen: next });
    return next;
  }

  public getUiPreferences(): AppUiPreferences {
    return { ...this.state.uiPreferences };
  }

  public setUiPreferences(next: Partial<AppUiPreferences>): void {
    const merged: AppUiPreferences = {
      ...this.state.uiPreferences,
      ...next,
    };
    applyUiPreferencesToDocument(merged);
    this.update({ uiPreferences: merged });
  }

  public getBrowserPreferences(): AppBrowserConfig {
    return { ...this.state.browserPreferences };
  }

  public setBrowserPreferences(next?: Partial<AppBrowserConfig>): void {
    const merged: AppBrowserConfig = {
      ...createDefaultBrowserConfig(),
      ...this.state.browserPreferences,
      ...(next ?? {}),
    };
    this.update({ browserPreferences: merged });
  }

  public getBehaviorPreferences(): {
    globalAutoApproveDefault: boolean;
    autoScrollStream: boolean;
    autoCollapseReasoningTools: boolean;
    notifyOnPermissionRequest: boolean;
    notifyOnResponseComplete: boolean;
    autoUpdateChecks: boolean;
    compactionThresholdRatio: number;
  } {
    return {
      globalAutoApproveDefault: this.state.globalAutoApproveDefault,
      autoScrollStream: this.state.autoScrollStream,
      autoCollapseReasoningTools: this.state.autoCollapseReasoningTools,
      notifyOnPermissionRequest: this.state.notifyOnPermissionRequest,
      notifyOnResponseComplete: this.state.notifyOnResponseComplete,
      autoUpdateChecks: this.state.autoUpdateChecks,
      compactionThresholdRatio: this.state.compactionThresholdRatio,
    };
  }

  public setBehaviorPreferences(opts: {
    globalAutoApproveDefault?: boolean;
    autoScrollStream?: boolean;
    autoCollapseReasoningTools?: boolean;
    notifyOnPermissionRequest?: boolean;
    notifyOnResponseComplete?: boolean;
    autoUpdateChecks?: boolean;
    compactionThresholdRatio?: number;
  }): void {
    const nextRatio = opts.compactionThresholdRatio;
    const validRatio =
      typeof nextRatio === "number" && Number.isFinite(nextRatio)
        ? Math.max(0.1, Math.min(1, nextRatio))
        : this.state.compactionThresholdRatio;
    this.update({
      globalAutoApproveDefault:
        opts.globalAutoApproveDefault ?? this.state.globalAutoApproveDefault,
      autoScrollStream: opts.autoScrollStream ?? this.state.autoScrollStream,
      autoCollapseReasoningTools:
        opts.autoCollapseReasoningTools ?? this.state.autoCollapseReasoningTools,
      notifyOnPermissionRequest:
        opts.notifyOnPermissionRequest ?? this.state.notifyOnPermissionRequest,
      notifyOnResponseComplete:
        opts.notifyOnResponseComplete ?? this.state.notifyOnResponseComplete,
      autoUpdateChecks: opts.autoUpdateChecks ?? this.state.autoUpdateChecks,
      compactionThresholdRatio: validRatio,
    });
  }

  public getLibraryOpen(): boolean {
    return this.state.libraryOpen;
  }

  public toggleLibrary(): boolean {
    const next = !this.state.libraryOpen;
    this.update({ libraryOpen: next });
    return next;
  }

  public getConnectorsOpen(): boolean {
    return this.state.connectorsOpen;
  }

  public toggleConnectors(): boolean {
    const next = !this.state.connectorsOpen;
    this.update({ connectorsOpen: next });
    return next;
  }

  public getActiveMode(): SessionMode {
    return this.state.activeMode;
  }

  public getEffectiveHostKind(): HostKind {
    return getEffectiveHostKind(this.state);
  }

  /**
   * Switches between `research` and `work` modes when permitted on the active surface.
   * Returns `true` if mode changed or already matched, or `false` if blocked (e.g., Mobile -> Work).
   */
  public getRemotePageOpen(): boolean {
    return this.state.remotePageOpen;
  }

  public setRemotePageOpen(open: boolean): void {
    this.update(open ? { remotePageOpen: true, settingsOpen: false } : { remotePageOpen: false });
  }

  public getRemoteControlled(): boolean {
    return this.state.remoteControlled;
  }

  public setRemoteControlled(controlled: boolean): void {
    this.update({ remoteControlled: controlled });
  }

  public setActiveMode(mode: SessionMode): boolean {
    if (!canSwitchModeOnHost(this.state.hostKind, mode, this.state.remoteStatus.connected)) {
      return false;
    }
    const patch: Partial<AppStateSnapshot> = { activeMode: mode };
    if (
      mode === "work" &&
      this.state.hostKind === "vscode" &&
      this.state.activeSessionId === null &&
      this.state.activeWorkspaceDir === null &&
      this.state.hostWorkspaceDir !== null
    ) {
      patch.activeWorkspaceDir = this.state.hostWorkspaceDir;
    }
    this.update(patch);
    return true;
  }

  public getIsMaximized(): boolean {
    return this.state.isMaximized;
  }

  public setIsMaximized(maximized: boolean): void {
    this.update({ isMaximized: maximized });
  }

  public getActiveMenu(): TitlebarMenuId | null {
    return this.state.activeMenu;
  }

  public setActiveMenu(menu: TitlebarMenuId | null): void {
    this.update({ activeMenu: menu });
  }

  public getActiveSessionId(): string | null {
    return this.state.activeSessionId;
  }

  public setActiveSessionId(sessionId: string | null): void {
    this.update({ activeSessionId: sessionId });
  }

  public getActiveWorkspaceDir(): string | null {
    return this.state.activeWorkspaceDir;
  }

  public setActiveWorkspaceDir(workspaceDir: string | null): void {
    this.update({
      activeWorkspaceDir: workspaceDir,
      activeBranchName: workspaceDir ? this.state.activeBranchName : null,
    });
  }

  public getHostWorkspaceDir(): string | null {
    return this.state.hostWorkspaceDir;
  }

  /** Updates the IDE-provided workspace folder (e.g., when VS Code opens/closes a folder). */
  public setHostWorkspaceDir(workspaceDir: string | null): void {
    const normalized = this.state.hostKind === "vscode" ? workspaceDir?.trim() || null : null;
    const patch: Partial<AppStateSnapshot> = { hostWorkspaceDir: normalized };
    if (
      this.state.hostKind === "vscode" &&
      this.state.activeSessionId === null &&
      this.state.activeMode === "work"
    ) {
      patch.activeWorkspaceDir = normalized;
      if (!normalized) {
        patch.activeBranchName = null;
      }
    }
    this.update(patch);
  }

  public getActiveBranchName(): string | null {
    return this.state.activeBranchName;
  }

  public setActiveBranchName(branchName: string | null): void {
    this.update({ activeBranchName: branchName });
  }

  public getActiveStreamingSessionId(): string | null {
    return this.state.activeStreamingSessionId;
  }

  public setActiveStreamingSessionId(sessionId: string | null): void {
    this.update({ activeStreamingSessionId: sessionId });
  }

  public getAutoApprove(): boolean {
    return this.state.autoApprove;
  }

  public setAutoApprove(enabled: boolean): void {
    this.update({ autoApprove: enabled });
  }

  public toggleAutoApprove(): boolean {
    const next = !this.state.autoApprove;
    this.update({ autoApprove: next });
    return next;
  }

  public getSelectedModel(mode: SessionMode = this.state.activeMode): SelectedModelConfig {
    return { ...this.state.selectedModelByMode[mode] };
  }

  public setSelectedModel(mode: SessionMode, next: SelectedModelConfig): void {
    const prev = this.state.selectedModelByMode[mode];
    if (
      prev.provider === next.provider &&
      prev.model === next.model &&
      prev.modelLabel === next.modelLabel &&
      prev.reasoning === next.reasoning &&
      prev.contextWindowLimit === next.contextWindowLimit
    ) {
      return;
    }
    this.update({
      selectedModelByMode: {
        ...this.state.selectedModelByMode,
        [mode]: { ...next },
      },
    });
  }

  public selectSession(sessionId: string | null, workspaceDir: string | null): void {
    this.update({
      activeSessionId: sessionId,
      activeWorkspaceDir: workspaceDir,
      activeBranchName: workspaceDir ? this.state.activeBranchName : null,
      // A new conversation starts with its overview open. Re-selecting the
      // current conversation preserves the user's choice, including a dismissal.
      overviewOpen:
        sessionId !== null &&
        (this.state.hostKind !== "mobile" || this.state.remoteStatus.connected) &&
        (sessionId !== this.state.activeSessionId || this.state.overviewOpen),
    });
  }

  public getAuthAccount(): GoogleAccountProfile | null {
    return this.state.authAccount;
  }

  public setAuthAccount(account: GoogleAccountProfile | null): void {
    this.update({ authAccount: account });
  }

  public getRemoteStatus(): RemoteCockpitState {
    return {
      ...this.state.remoteStatus,
      devices: [...this.state.remoteStatus.devices],
    };
  }

  public setRemoteStatus(next: {
    connected: boolean;
    deviceId: string | null;
    device?: RemoteDeviceInfo | null;
  }): void {
    const patch: Partial<AppStateSnapshot> = {
      remoteStatus: {
        ...this.state.remoteStatus,
        connected: next.connected,
        deviceId: next.deviceId,
        device: next.device ?? null,
      },
    };
    if (!next.connected && this.state.hostKind === "mobile") {
      patch.overviewOpen = false;
      if (this.state.activeMode === "work") {
        patch.activeMode = "research";
        patch.activeSessionId = null;
        patch.activeWorkspaceDir = null;
      }
    }
    this.update(patch);
  }

  public setRemoteDevices(devices: RemoteDeviceInfo[]): void {
    this.update({
      remoteStatus: {
        ...this.state.remoteStatus,
        devices: [...devices],
      },
    });
  }

  /** Registers a listener invoked synchronously whenever any tracked field changes. */
  public subscribe(listener: StateChangeListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  /** Resets all fields back to initial defaults (intended for deterministic unit tests). */
  public resetForTests(): void {
    this.state = {
      ...DEFAULT_SNAPSHOT,
      uiPreferences: createDefaultUiPreferences(),
      selectedModelByMode: createDefaultSelectedModels(),
      remoteStatus: createDefaultRemoteStatus(),
    };
    this.notify();
  }

  private update(patch: Partial<AppStateSnapshot>): void {
    let changed = false;
    for (const key of Object.keys(patch) as Array<keyof AppStateSnapshot>) {
      if (this.state[key] !== patch[key]) {
        changed = true;
        break;
      }
    }
    if (!changed) {
      return;
    }

    this.state = { ...this.state, ...patch };
    this.notify();
  }

  private notify(): void {
    const snapshot = this.getSnapshot();
    for (const listener of this.listeners) {
      listener(snapshot);
    }
  }
}

/** Singleton shared UI state instance imported across feature modules. */
export const appState = new AppStateManager();
