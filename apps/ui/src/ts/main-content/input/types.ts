/**
 * TypeScript interfaces for the cross-surface Main Content Input Panel
 * (`apps/ui/src/ts/main-content/input/types.ts`).
 *
 * Separates pure DOM-free view-model calculations (`state.ts`) from popover
 * menus (`menu.ts`) and DOM orchestration (`input.ts`).
 */

import type {
  HostKind,
  ProviderInfo,
  ReasoningEffort,
  SessionMode,
  SessionSummary,
} from "../../shared/types.js";

/** Supported Liquid Glass popover triggers inside the input panel. */
export type InputPopoverKind = "project" | "branch" | "attach" | "model" | "slash" | "mention";

/** Slash command entry displayed in the `/` drop-up menu. */
export interface SlashCommandDescriptor {
  id: string;
  command: string;
  label: string;
  description: string;
  iconClass: string;
  workOnly: boolean;
}

/** Category entry displayed in the `@` mention drop-up menu. */
export type MentionCategoryId =
  | "files"
  | "directories"
  | "rules"
  | "conversation"
  | "terminal"
  | "google_drive";

export interface MentionCategoryDescriptor {
  id: MentionCategoryId;
  label: string;
  subtitle?: string;
  iconClass: string;
  requiresWorkspace: boolean;
  /** Optional inline token inserted directly if there is no drill-down picker. */
  directToken?: string;
}

/** Compact MCP catalog entry returned by the host executing Work. */
export interface McpSlashServer {
  server_id: string;
  description: string | null;
}

/** Parsed `/` or `@` trigger query at the current textarea cursor. */
export interface InputTriggerMatch {
  trigger: "/" | "@";
  query: string;
  startIndex: number;
  endIndex: number;
}

/** Draft file or image attachment queued in the input pill before sending. */
export interface InputAttachmentDraft {
  id: string;
  filename: string;
  mimeType: string;
  sizeBytes: number;
  isImage: boolean;
  dataBase64?: string;
}

/** Computed geometry and tooltip details for the footer Context Window ring. */
export interface ContextUsageMetrics {
  /** Whether a positive model/session context limit is known and configured. */
  isConfigured: boolean;
  usedTokens: number;
  limitTokens: number;
  compactionThresholdRatio: number;
  percent: number;
  isWarning: boolean;
  isCritical: boolean;
  strokeDasharray: string;
  strokeDashoffset: number;
  tooltipText: string;
}

/** Ephemeral local input state supplied to `buildInputDisplayModel`. */
export interface InputLocalState {
  draftText: string;
  attachments: InputAttachmentDraft[];
  draftHasUserMessage: boolean;
  isVoiceListening: boolean;
  usedInputTokens: number;
  contextWindowLimit: number;
  compactionThresholdRatio: number;
  availableBranches: string[];
  providers: ProviderInfo[];
}

/**
 * Pure, DOM-free presentation view-model for `#main-input-region`.
 * Drives project/branch header visibility, footer controls,
 * and submit/stop state identically across Desktop, Mobile, VS Code, and Chrome.
 */
export interface InputDisplayModel {
  hostKind: HostKind;
  activeMode: SessionMode;
  activeSession: SessionSummary | null;
  resolvedWorkspaceDir: string | null;
  showProjectBranchBar: boolean;
  projectName: string;
  hasGitRepo: boolean;
  branchName: string;
  placeholderText: string;
  showAutoApproveButton: boolean;
  autoApproveEnabled: boolean;
  autoApproveTooltip: string;
  contextMetrics: ContextUsageMetrics;
  /** True once a concrete provider and model ID are selected for the active mode. */
  hasSelectedModel: boolean;
  providerId: string;
  providerIconClass: string;
  modelId: string;
  modelLabel: string;
  reasoningEffort: ReasoningEffort;
  reasoningLabel: string;
  showReasoningLabel: boolean;
  isVoiceListening: boolean;
  isStreaming: boolean;
  canSubmit: boolean;
  hasAttachments: boolean;
}

/** Viewport-clamped coordinates for floating input popovers. */
export interface FloatingPopoverCoords {
  left: number;
  top: number;
  placement: "top" | "bottom";
}
