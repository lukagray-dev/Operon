/**
 * Pure state, visibility, textarea auto-grow, and context-ring math for the
 * Main Content Input Panel (`apps/ui/src/ts/main-content/input/state.ts`).
 *
 * Kept 100% DOM-free so every surface rule, pre-first-message project/branch
 * transition, context ring fill calculation, and popover clamping behavior
 * can be exhaustively unit-tested in Node.
 */

import { extractWorkspaceFolderName } from "../../left-sidebar/state.js";
import type { AppStateSnapshot } from "../../shared/state.js";
import type { ReasoningEffort, SessionSummary } from "../../shared/types.js";
import type {
  ContextUsageMetrics,
  FloatingPopoverCoords,
  InputDisplayModel,
  InputLocalState,
} from "./types.js";

const VIEWPORT_MARGIN_PX = 8;
const POPOVER_GAP_PX = 8;
const CONTEXT_RING_RADIUS = 9;
const CONTEXT_RING_CIRCUMFERENCE = 2 * Math.PI * CONTEXT_RING_RADIUS;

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
 * Determines whether the Project + Git Branch header strip should wrap the input pill.
 *
 * Rules:
 * - Strictly visible ONLY in `work` mode with a non-null, non-channel `workspace_dir`.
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

  if (activeSession && activeSession.channel !== null) {
    return false;
  }

  const hasUserMessage = (activeSession?.message_count ?? 0) > 0 || draftHasUserMessage;
  if (hasUserMessage) {
    return false;
  }

  const workspaceDir = activeSession
    ? activeSession.workspace_dir
    : snapshot.activeWorkspaceDir;

  return Boolean(workspaceDir && workspaceDir.trim().length > 0);
}

/**
 * Computes exact SVG stroke progress and detailed hover tooltip text for the
 * footer Context Window ring indicator (`r = 9` inside `24x24` viewBox).
 */
export function computeContextUsageMetrics(
  usedTokens: number,
  limitTokens: number,
  compactionThresholdRatio: number = 0.95,
): ContextUsageMetrics {
  const safeLimit = Math.max(1, Math.round(limitTokens));
  const safeUsed = Math.max(0, Math.round(usedTokens));
  const safeThreshold = Math.max(0.1, Math.min(1, compactionThresholdRatio));
  const ratio = Math.max(0, Math.min(1, safeUsed / safeLimit));
  const percent = Math.round(ratio * 1000) / 10;
  const strokeDashoffset = Number((CONTEXT_RING_CIRCUMFERENCE * (1 - ratio)).toFixed(3));
  const thresholdPercent = Math.round(safeThreshold * 100);

  return {
    usedTokens: safeUsed,
    limitTokens: safeLimit,
    compactionThresholdRatio: safeThreshold,
    percent,
    isWarning: ratio >= 0.8 && ratio < safeThreshold,
    isCritical: ratio >= safeThreshold,
    strokeDasharray: CONTEXT_RING_CIRCUMFERENCE.toFixed(3),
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
      ? sessions.find((item) => item.id === snapshot.activeSessionId && !item.archived) ?? null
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
  const effectiveLimit =
    local.contextWindowLimit > 0
      ? local.contextWindowLimit
      : selectedModel.contextWindowLimit;

  const isStreaming =
    snapshot.activeStreamingSessionId !== null &&
    snapshot.activeStreamingSessionId === snapshot.activeSessionId;

  const hasDraftContent =
    local.draftText.trim().length > 0 || local.attachments.length > 0;

  return {
    hostKind: snapshot.hostKind,
    activeMode: snapshot.activeMode,
    activeSession,
    resolvedWorkspaceDir,
    showProjectBranchBar,
    projectName: resolvedWorkspaceDir ? extractWorkspaceFolderName(resolvedWorkspaceDir) : "",
    branchName: snapshot.activeBranchName?.trim() || "main",
    placeholderText:
      snapshot.activeMode === "research"
        ? "Ask anything to research..."
        : "Ask anything, @ to mention, / for actions",
    autoApproveEnabled: snapshot.autoApprove,
    autoApproveTooltip: snapshot.autoApprove
      ? "Auto-approve: On (Allow tool calls automatically)"
      : "Auto-approve: Off (Ask before sensitive tools)",
    contextMetrics: computeContextUsageMetrics(
      local.usedInputTokens,
      effectiveLimit,
      local.compactionThresholdRatio,
    ),
    providerId: selectedModel.provider,
    providerIconClass: resolveProviderIconClass(selectedModel.provider),
    modelId: selectedModel.model,
    modelLabel: selectedModel.modelLabel,
    reasoningEffort: selectedModel.reasoning,
    reasoningLabel:
      selectedModel.reasoning === "off"
        ? ""
        : formatReasoningLabel(selectedModel.reasoning),
    showReasoningLabel: selectedModel.reasoning !== "off",
    isVoiceListening: local.isVoiceListening,
    isStreaming,
    canSubmit: isStreaming || hasDraftContent,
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
  const preferredLeft =
    align === "end" ? anchorRect.right - popoverSize.width : anchorRect.left;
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
