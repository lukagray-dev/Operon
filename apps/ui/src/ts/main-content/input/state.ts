/**
 * Pure state, visibility, textarea auto-grow, and context-ring math for the
 * Main Content Input Panel (`apps/ui/src/ts/main-content/input/state.ts`).
 *
 * Kept 100% DOM-free so every surface rule, pre-first-message project/branch
 * transition, context ring fill calculation, and popover clamping behavior
 * can be exhaustively unit-tested in Node.
 */

import { extractWorkspaceFolderName } from "../../left-sidebar/state.js";
import { isMobileRemoteDisconnected } from "../../remote/state.js";
import type { AppStateSnapshot } from "../../shared/state.js";
import type { HostKind, ReasoningEffort, SessionMode, SessionSummary } from "../../shared/types.js";
import type {
  ContextUsageMetrics,
  FloatingPopoverCoords,
  InputDisplayModel,
  InputLocalState,
  InputTriggerMatch,
  MentionCategoryDescriptor,
  SlashCommandDescriptor,
} from "./types.js";

const VIEWPORT_MARGIN_PX = 8;
const POPOVER_GAP_PX = 8;
const CONTEXT_RING_RADIUS = 9;
const CONTEXT_RING_CIRCUMFERENCE = 2 * Math.PI * CONTEXT_RING_RADIUS;

/** Fallback label shown on `#btn-input-model` when no provider/model is active yet. */
export const UNSELECTED_MODEL_LABEL = "Select model";

const REASONING_LABELS: Record<ReasoningEffort, string> = {
  off: "Off",
  low: "Low",
  medium: "Medium",
  high: "High",
};

const PROVIDER_ICON_CLASSES: Record<string, string> = {
  gemini: "icon-provider-google",
  google: "icon-provider-google",
  anthropic: "icon-provider-anthropic",
  openai: "icon-provider-openai",
  openrouter: "icon-provider-openrouter",
  deepseek: "icon-provider-deepseek",
  groq: "icon-provider-groq",
  mistral: "icon-provider-mistral",
  ollama: "icon-provider-ollama",
  qwen: "icon-provider-qwen",
  moonshot: "icon-provider-moonshot",
  nvidia: "icon-provider-nvidia",
  huggingface: "icon-provider-huggingface",
};

/** Maps a reasoning effort identifier to its display label (`Off`..`High`). */
export function formatReasoningLabel(effort: ReasoningEffort): string {
  return REASONING_LABELS[effort] ?? "Medium";
}

/** Resolves the bundled SVG icon class for a provider ID. */
export function resolveProviderIconClass(providerId: string): string {
  const normalized = providerId.trim().toLowerCase();
  return PROVIDER_ICON_CLASSES[normalized] ?? "icon-provider-custom";
}

/** Formats byte counts into human-readable attachment chip badges. */
export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/**
 * Computes the textarea height and scroll flag so the composer grows smoothly
 * up to ~6.5 visible lines before transitioning to vertical scrolling.
 */
export function computeTextareaAutoHeight(
  scrollHeight: number,
  lineHeightPx: number,
  maxLines: number = 6.5,
  minHeightPx: number = 22,
): { heightPx: number; shouldScroll: boolean } {
  const safeLineHeight = Math.max(16, lineHeightPx);
  const maxHeightPx = Math.round(safeLineHeight * maxLines);
  const clamped = Math.max(minHeightPx, Math.min(maxHeightPx, Math.ceil(scrollHeight)));
  return {
    heightPx: clamped,
    shouldScroll: Math.ceil(scrollHeight) > maxHeightPx,
  };
}

/**
 * Returns `true` only when `activeSession` is a read-only external MCP connector session.
 * Draft launches (`activeSession === null`) must return `false` so users can send prompts directly.
 */
export function isConnectorSession(activeSession: SessionSummary | null): boolean {
  return activeSession !== null && activeSession.connector_id !== null;
}

/**
 * Determines whether the Project + Git Branch header strip should wrap the input pill.
 *
 * Rules:
 * - Strictly visible ONLY in `work` mode with a non-null, non-connector `workspace_dir`.
 * - Strictly visible ONLY before the first user message is sent (`message_count === 0`).
 * - Never visible in `research` mode on any surface.
 */
export function shouldShowProjectBranchBar(
  snapshot: AppStateSnapshot,
  activeSession: SessionSummary | null,
  draftHasUserMessage: boolean,
): boolean {
  if (snapshot.activeMode !== "work") {
    return false;
  }

  if (activeSession && activeSession.connector_id !== null) {
    return false;
  }

  const hasUserMessage = (activeSession?.message_count ?? 0) > 0 || draftHasUserMessage;
  if (hasUserMessage) {
    return false;
  }

  const workspaceDir = activeSession ? activeSession.workspace_dir : snapshot.activeWorkspaceDir;

  return Boolean(workspaceDir && workspaceDir.trim().length > 0);
}

/**
 * Computes exact SVG stroke progress and detailed hover tooltip text for the
 * footer Context Window ring indicator (`r = 9` inside `24x24` viewBox).
 *
 * When `limitTokens <= 0` (for example, before any model or session context limit
 * is configured), returns an empty ring with an explicit unavailable message
 * instead of fabricating a placeholder token cap.
 */
export function computeContextUsageMetrics(
  usedTokens: number,
  limitTokens: number,
  compactionThresholdRatio: number = 0.95,
): ContextUsageMetrics {
  const safeUsed = Number.isFinite(usedTokens) ? Math.max(0, Math.round(usedTokens)) : 0;
  const safeThreshold = Math.max(0.1, Math.min(1, compactionThresholdRatio));
  const strokeDasharray = CONTEXT_RING_CIRCUMFERENCE.toFixed(3);

  if (!Number.isFinite(limitTokens) || limitTokens <= 0) {
    return {
      isConfigured: false,
      usedTokens: safeUsed,
      limitTokens: 0,
      compactionThresholdRatio: safeThreshold,
      percent: 0,
      isWarning: false,
      isCritical: false,
      strokeDasharray,
      strokeDashoffset: Number(strokeDasharray),
      tooltipText:
        safeUsed > 0
          ? `Context window: ${safeUsed.toLocaleString("en-US")} tokens used (limit unavailable)`
          : "Context window: Unavailable (no model selected)",
    };
  }

  const safeLimit = Math.max(1, Math.round(limitTokens));
  const ratio = Math.max(0, Math.min(1, safeUsed / safeLimit));
  const percent = Math.round(ratio * 1000) / 10;
  const strokeDashoffset = Number((CONTEXT_RING_CIRCUMFERENCE * (1 - ratio)).toFixed(3));
  const thresholdPercent = Math.round(safeThreshold * 100);

  return {
    isConfigured: true,
    usedTokens: safeUsed,
    limitTokens: safeLimit,
    compactionThresholdRatio: safeThreshold,
    percent,
    isWarning: ratio >= 0.8 && ratio < safeThreshold,
    isCritical: ratio >= safeThreshold,
    strokeDasharray,
    strokeDashoffset,
    tooltipText: `Context window: ${safeUsed.toLocaleString("en-US")} / ${safeLimit.toLocaleString("en-US")} tokens (${percent}%) · Auto-compacts at ${thresholdPercent}%`,
  };
}

/**
 * Computes the complete view-model for `#main-input-region` across all four
 * surfaces (`desktop`, `mobile`, `vscode`, `chrome`).
 */
export function buildInputDisplayModel(
  snapshot: AppStateSnapshot,
  sessions: SessionSummary[],
  local: InputLocalState,
): InputDisplayModel {
  const activeSession =
    snapshot.activeSessionId !== null
      ? (sessions.find((item) => item.id === snapshot.activeSessionId) ?? null)
      : null;

  const resolvedWorkspaceDir =
    snapshot.activeMode === "research"
      ? null
      : activeSession
        ? activeSession.workspace_dir
        : snapshot.activeWorkspaceDir;

  const showProjectBranchBar = shouldShowProjectBranchBar(
    snapshot,
    activeSession,
    local.draftHasUserMessage,
  );

  const selectedModel = snapshot.selectedModelByMode[snapshot.activeMode];
  const hasSelectedModel =
    selectedModel.provider.trim().length > 0 && selectedModel.model.trim().length > 0;
  // Session-reported context limits take precedence once active; otherwise use the
  // currently selected model's limit (or 0 when unconfigured so no fake cap shows).
  const effectiveLimit =
    local.contextWindowLimit > 0
      ? local.contextWindowLimit
      : hasSelectedModel
        ? selectedModel.contextWindowLimit
        : 0;

  const isStreaming =
    snapshot.activeStreamingSessionId !== null &&
    snapshot.activeStreamingSessionId === snapshot.activeSessionId;
  const remoteBlocked = isMobileRemoteDisconnected(snapshot);

  const hasDraftContent = local.draftText.trim().length > 0 || local.attachments.length > 0;
  const showReasoningLabel = hasSelectedModel && selectedModel.reasoning !== "off";

  const activeBranch = snapshot.activeBranchName?.trim() || "";
  const hasGitRepo = activeBranch.length > 0 || local.availableBranches.length > 0;

  const compactPrompt = parseCompactSlashCommand(local.draftText);
  const effectiveThresholdRatio =
    typeof snapshot.compactionThresholdRatio === "number" &&
    Number.isFinite(snapshot.compactionThresholdRatio)
      ? snapshot.compactionThresholdRatio
      : local.compactionThresholdRatio;
  const canCompact =
    compactPrompt !== null &&
    !isStreaming &&
    hasSelectedModel &&
    activeSession !== null &&
    local.draftHasUserMessage;

  return {
    hostKind: snapshot.hostKind,
    activeMode: snapshot.activeMode,
    activeSession,
    resolvedWorkspaceDir,
    showProjectBranchBar,
    projectName: resolvedWorkspaceDir ? extractWorkspaceFolderName(resolvedWorkspaceDir) : "",
    hasGitRepo,
    branchName: hasGitRepo ? activeBranch || local.availableBranches[0] || "" : "No repo",
    placeholderText: remoteBlocked
      ? "Connect to a Desktop or VS Code host above..."
      : snapshot.activeMode === "research"
        ? "Ask anything to research..."
        : "Ask anything, @ to mention, / for actions",
    showAutoApproveButton: snapshot.activeMode !== "research",
    autoApproveEnabled: snapshot.autoApprove,
    autoApproveTooltip: snapshot.autoApprove
      ? "Auto-approve: On (Allow tool calls automatically)"
      : "Auto-approve: Off (Ask before sensitive tools)",
    contextMetrics: computeContextUsageMetrics(
      local.usedInputTokens,
      effectiveLimit,
      effectiveThresholdRatio,
    ),
    hasSelectedModel,
    providerId: selectedModel.provider,
    providerIconClass: hasSelectedModel ? resolveProviderIconClass(selectedModel.provider) : "",
    modelId: selectedModel.model,
    modelLabel: hasSelectedModel
      ? selectedModel.modelLabel.trim() || selectedModel.model
      : UNSELECTED_MODEL_LABEL,
    reasoningEffort: selectedModel.reasoning,
    reasoningLabel: showReasoningLabel ? formatReasoningLabel(selectedModel.reasoning) : "",
    showReasoningLabel,
    isVoiceListening: local.isVoiceListening,
    isStreaming,
    canSubmit:
      !remoteBlocked &&
      (isStreaming ||
        (compactPrompt !== null
          ? canCompact
          : (hasDraftContent && hasSelectedModel) ||
            parseSideQuestionPrompt(local.draftText) !== null)),
    hasAttachments: local.attachments.length > 0,
  };
}

/**
 * Computes viewport-clamped `(left, top)` coordinates for input panel popovers
 * (Project, Git Branch, Attach `+`, and Model/Reasoning).
 *
 * Prefers opening above `anchorRect` when docked at the bottom of `#content-pane`,
 * flipping below cleanly if there is insufficient room above (or when centered).
 */
export function computeInputPopoverCoordinates(
  anchorRect: { left: number; right: number; top: number; bottom: number },
  popoverSize: { width: number; height: number },
  viewportSize: { width: number; height: number },
  align: "start" | "end" = "start",
  preferAbove: boolean = true,
  margin: number = VIEWPORT_MARGIN_PX,
  gap: number = POPOVER_GAP_PX,
): FloatingPopoverCoords {
  const preferredLeft = align === "end" ? anchorRect.right - popoverSize.width : anchorRect.left;
  const maxLeft = Math.max(margin, viewportSize.width - popoverSize.width - margin);
  const left = Math.round(Math.max(margin, Math.min(maxLeft, preferredLeft)));

  const aboveTop = anchorRect.top - popoverSize.height - gap;
  const belowTop = anchorRect.bottom + gap;
  const fitsAbove = aboveTop >= margin;
  const fitsBelow = belowTop + popoverSize.height <= viewportSize.height - margin;

  if (preferAbove) {
    if (fitsAbove || !fitsBelow) {
      const clampedTop = Math.max(
        margin,
        Math.min(Math.max(margin, viewportSize.height - popoverSize.height - margin), aboveTop),
      );
      return { left, top: Math.round(clampedTop), placement: "top" };
    }
    return { left, top: Math.round(belowTop), placement: "bottom" };
  }

  if (fitsBelow || !fitsAbove) {
    const clampedTop = Math.max(
      margin,
      Math.min(Math.max(margin, viewportSize.height - popoverSize.height - margin), belowTop),
    );
    return { left, top: Math.round(clampedTop), placement: "bottom" };
  }
  return { left, top: Math.round(aboveTop), placement: "top" };
}

/**
 * Updates `local.contextWindowLimit` whenever the user switches the active model in the
 * footer (even mid-session when `usedInputTokens > 0`), so the footer ring and tooltip
 * immediately reflect the newly selected model's token capacity before the next turn runs.
 */
export function applySelectedModelContextLimit(
  local: Pick<InputLocalState, "contextWindowLimit">,
  nextContextWindowLimit: number,
): number {
  const safeLimit =
    Number.isFinite(nextContextWindowLimit) && nextContextWindowLimit > 0
      ? Math.round(nextContextWindowLimit)
      : 0;
  local.contextWindowLimit = safeLimit;
  return safeLimit;
}

const SLASH_COMMANDS: ReadonlyArray<SlashCommandDescriptor> = [
  {
    id: "side-question",
    command: "/side-question",
    label: "Side Question",
    description: "Ask a quick side question without derailing the main thread.",
    iconClass: "icon-input-ask",
    workOnly: false,
  },
  {
    id: "compact",
    command: "/compact",
    label: "Compact",
    description: "Compact the conversation now to free up the context window.",
    iconClass: "icon-input-compact",
    workOnly: false,
  },
  {
    id: "grill",
    command: "/grill",
    label: "Grill",
    description: "Interview me to align on requirements and design decisions.",
    iconClass: "icon-input-ask",
    workOnly: false,
  },
  {
    id: "plan",
    command: "/plan",
    label: "Plan",
    description: "Plan carefully before executing a task.",
    iconClass: "icon-input-plan",
    workOnly: true,
  },
  {
    id: "cron",
    command: "/cron",
    label: "Cron",
    description: "Run an instruction on a recurring schedule or one-time timer.",
    iconClass: "icon-input-cron",
    workOnly: false,
  },
];

/** Extract the composer command while keeping its server ID out of the prompt. */
export function parseMcpSlashPrompt(text: string): { serverId: string; text: string } | null {
  const match = /^\/mcp:([^\s]+)(?=\s|$)([\s\S]*)$/.exec(text.trimStart());
  if (!match) return null;
  try {
    return { serverId: decodeURIComponent(match[1]!), text: match[2]!.trim() };
  } catch {
    return null;
  }
}

/** Only a leading, complete slash command should leave the main conversation. */
export function parseSideQuestionPrompt(text: string): string | null {
  const match = /^\/side-question(?=\s|$)([\s\S]*)$/.exec(text.trimStart());
  return match ? match[1].trim() : null;
}

/** Only a leading, complete `/compact` command triggers manual compaction. */
export function parseCompactSlashCommand(text: string): string | null {
  const match = /^\/compact(?=\s|$)([\s\S]*)$/.exec(text.trimStart());
  return match ? match[1].trim() : null;
}

/**
 * Returns slash commands available for `mode`, optionally filtered by `query`.
 * Research mode excludes Work-only commands (`Plan`).
 */
export function getSlashCommandsForMode(
  mode: SessionMode,
  query: string = "",
): SlashCommandDescriptor[] {
  const needle = query.trim().toLowerCase();
  return SLASH_COMMANDS.filter((cmd) => {
    if (mode === "research" && cmd.workOnly) {
      return false;
    }
    if (!needle) {
      return true;
    }
    return (
      cmd.label.toLowerCase().includes(needle) ||
      cmd.command.slice(1).toLowerCase().includes(needle) ||
      cmd.description.toLowerCase().includes(needle)
    );
  });
}

/**
 * Returns `@` mention categories available for `mode` and `hostKind`.
 * Research mode omits workspace-dependent `Files` and `Directories`.
 * `Terminal` is only available on hosts with an integrated terminal (`desktop`, `vscode`).
 */
export function getMentionCategoriesForMode(
  mode: SessionMode,
  hostKind: HostKind | boolean,
  hasWorkspace: boolean,
  query: string = "",
): MentionCategoryDescriptor[] {
  const showTerminal =
    typeof hostKind === "string" ? hostKind === "desktop" || hostKind === "vscode" : false;
  const all: MentionCategoryDescriptor[] = [
    {
      id: "files",
      label: "Files",
      subtitle: "Search workspace files",
      iconClass: "icon-input-file",
      requiresWorkspace: true,
    },
    {
      id: "directories",
      label: "Directories",
      subtitle: "Search workspace folders",
      iconClass: "icon-input-folder",
      requiresWorkspace: true,
    },
    {
      id: "rules",
      label: "Rules",
      subtitle: "Browse rules",
      iconClass: "icon-input-rules",
      requiresWorkspace: false,
    },
    ...(showTerminal
      ? [
          {
            id: "terminal" as const,
            label: "Terminal",
            subtitle: "Include last 200 lines of terminal output",
            iconClass: "icon-input-terminal",
            requiresWorkspace: false,
            directToken: "@terminal",
          },
        ]
      : []),
  ];

  const needle = query.trim().toLowerCase();
  return all.filter((cat) => {
    if (mode === "research" && cat.requiresWorkspace) {
      return false;
    }
    if (cat.requiresWorkspace && !hasWorkspace) {
      return false;
    }
    if (!needle) {
      return true;
    }
    return (
      cat.label.toLowerCase().includes(needle) ||
      (cat.subtitle ?? "").toLowerCase().includes(needle)
    );
  });
}

/** Returns `true` when `text` contains a standalone `@terminal` mention token. */
export function hasTerminalMention(text: string): boolean {
  return /(^|\s)@terminal(?=\s|$|[.,!?;:])/.test(text);
}

/**
 * Detects an active `/` or `@` trigger at `cursorPos` when the trigger appears
 * at index 0 or immediately after whitespace (` ` / `\n` / `\t`).
 */
export function detectInputTrigger(text: string, cursorPos: number): InputTriggerMatch | null {
  const safeCursor = Math.max(0, Math.min(text.length, cursorPos));
  const beforeCursor = text.slice(0, safeCursor);

  for (let i = beforeCursor.length - 1; i >= 0; i -= 1) {
    const ch = beforeCursor[i];
    if (ch === "/" || ch === "@") {
      const prevChar = i > 0 ? beforeCursor[i - 1] : "";
      if (i === 0 || /\s/.test(prevChar)) {
        const query = beforeCursor.slice(i + 1);
        return {
          trigger: ch,
          query,
          startIndex: i,
          endIndex: safeCursor,
        };
      }
      return null;
    }
    if (/\s/.test(ch)) {
      return null;
    }
  }
  return null;
}
