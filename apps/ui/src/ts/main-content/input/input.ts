/**
 * Cross-Surface Main Content Input Panel Controller (`apps/ui/src/ts/main-content/input/input.ts`).
 *
 * Mounts `#main-workspace-stage` and `#main-input-region` across Desktop, Mobile,
 * VS Code, and Chrome:
 * - Always docked at the bottom of `#content-pane` below `#main-messages-area`.
 * - Shows the Project & Git Branch header wrapper strictly in `work` mode with a
 *   project `workspace_dir` before the 1st user message (never in `research` mode).
 * - Auto-grows `#prompt-textarea` up to ~6.5 visible lines before scrolling.
 * - Renders footer controls: `[auto-approve]`, `[context ring + hover tooltip]`,
 *   and `[provider icon] Model Name Level v`.
 * - Dispatches `session.create` / `session.send` / `session.cancel` via `getRpc()`.
 */

import { refreshSidebarContent } from "../../left-sidebar/sidebar.js";
import { sidebarState } from "../../left-sidebar/state.js";
import { openSideQuestion } from "../../right-sidebar/main-content/side-question/actions.js";
import { readActiveTerminalTail } from "../../right-sidebar/main-content/terminal/main-content/terminalMain.js";
import { getRpc } from "../../shared/rpc.js";
import {
  createDraftAttachmentTile,
  DRAFT_ATTACHMENT_LIMIT,
  readDraftAttachment,
} from "../../shared/attachmentPreview.js";
import { appState } from "../../shared/state.js";
import { showActionDialog } from "../../shared/dialog.js";
import { notifyUserPromptSubmitted, refreshSessionMessages } from "../messages/messages.js";
import { messagesState } from "../messages/shared/state.js";
import type {
  HostKind,
  ReasoningEffort,
  SessionEventNotification,
  SessionMode,
  SessionSendAttachment,
  StorageChangedNotification,
} from "../../shared/types.js";
import {
  cancelSessionTurnIpc,
  checkoutWorkspaceBranchIpc,
  compactSessionIpc,
  createSessionIpc,
  fetchModelMetadataIpc,
  getSessionContextIpc,
  listMcpServersIpc,
  listProvidersIpc,
  listWorkspaceBranchesIpc,
  moveSessionIpc,
  readVsCodeTerminalRecentIpc,
  sendSessionMessageIpc,
} from "./ipc.js";
import {
  dismissInputPopovers,
  getActiveInputPopoverKind,
  handleInputPopoverKeydown,
  handleTriggerPopoverKeydown,
  isTriggerPopoverOpen,
  showTriggerPopover,
  toggleInputPopover,
  type InputPopoverCallbacks,
} from "./menu.js";
import {
  applySelectedModelContextLimit,
  buildInputDisplayModel,
  computeTextareaAutoHeight,
  detectInputTrigger,
  hasTerminalMention,
  isConnectorSession,
  parseCompactSlashCommand,
  parseSideQuestionPrompt,
  parseMcpSlashPrompt,
} from "./state.js";
import type { InputDisplayModel, InputLocalState, InputTriggerMatch } from "./types.js";
import { WebViewVoiceController } from "./voice.js";

const MAX_TEXTAREA_LINES = 6.5;
const voiceController = new WebViewVoiceController();

const localState: InputLocalState = {
  draftText: "",
  attachments: [],
  draftHasUserMessage: false,
  isVoiceListening: false,
  usedInputTokens: 0,
  // Starts at 0 (unconfigured) until a session context bundle or selected model
  // provides a real token limit.
  contextWindowLimit: 0,
  compactionThresholdRatio: 0.95,
  availableBranches: [],
  providers: [],
};

let lastLoadedContextSessionId: string | null = null;
let lastLoadedBranchWorkspace: string | null = null;
let attachmentSeq = 1;
let pendingAttachmentReads = 0;
let currentModel: InputDisplayModel | null = null;
let voiceErrorTooltip: string | null = null;
let providerCatalogPromise: Promise<void> | null = null;
let isSubmittingPrompt = false;

type LiveInputEmitter = (event: {
  kind: "draft_text" | "popover" | "focus_composer";
  text?: string | null;
  target?: string | null;
}) => void;

let remoteInputEmitter: LiveInputEmitter | null = null;
let suppressRemoteInputEmit = false;
let draftSyncTimer: number | undefined;

/** Registers the P2P Remote Control live-input callback (decouples `input.ts` from `remote/`). */
export function registerRemoteInputEmitter(emitter: LiveInputEmitter | null): void {
  remoteInputEmitter = emitter;
}

function emitLiveDraft(text: string, immediate = false): void {
  if (suppressRemoteInputEmit || !remoteInputEmitter) return;
  if (draftSyncTimer !== undefined) {
    window.clearTimeout(draftSyncTimer);
    draftSyncTimer = undefined;
  }
  if (immediate) {
    remoteInputEmitter({ kind: "draft_text", text });
    return;
  }
  draftSyncTimer = window.setTimeout(() => {
    draftSyncTimer = undefined;
    remoteInputEmitter?.({ kind: "draft_text", text: localState.draftText });
  }, 40);
}

function emitLivePopoverState(): void {
  if (suppressRemoteInputEmit || !remoteInputEmitter) return;
  remoteInputEmitter({ kind: "popover", target: getActiveInputPopoverKind() });
}

/** Applies live draft text mirrored from the paired remote peer without echoing back. */
export function applyRemoteDraftText(text: string): void {
  const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
  suppressRemoteInputEmit = true;
  try {
    localState.draftText = text;
    if (textarea && textarea.value !== text) {
      textarea.value = text;
      resizeTextarea(textarea);
    }
    renderInputPanel();
  } finally {
    suppressRemoteInputEmit = false;
  }
}

/** Opens or closes an input popover mirrored from the paired remote peer without echoing back. */
export function applyRemoteInputPopover(target: string | null): void {
  suppressRemoteInputEmit = true;
  try {
    if (!target) {
      dismissInputPopovers();
      return;
    }
    if (getActiveInputPopoverKind() === target) {
      return;
    }
    const anchorId =
      target === "model"
        ? "btn-input-model"
        : target === "project"
          ? "btn-input-project"
          : target === "branch"
            ? "btn-input-branch"
            : target === "attach"
              ? "btn-input-attach"
              : null;
    const anchor = anchorId ? document.getElementById(anchorId) : null;
    if (!anchor) return;
    if (target === "model" || target === "project" || target === "branch" || target === "attach") {
      const ready = localState.providers.length > 0 ? Promise.resolve() : loadProviderCatalog();
      void ready.then(() => {
        if (getActiveInputPopoverKind() === target) return;
        suppressRemoteInputEmit = true;
        try {
          toggleInputPopover(
            target,
            anchor,
            getDisplayModel(),
            localState.availableBranches,
            localState.providers,
            getPopoverCallbacks(),
          );
        } finally {
          suppressRemoteInputEmit = false;
        }
      });
    }
  } finally {
    suppressRemoteInputEmit = false;
  }
}

function getDisplayModel(): InputDisplayModel {
  currentModel = buildInputDisplayModel(
    appState.getSnapshot(),
    sidebarState.getSessions(),
    localState,
  );
  return currentModel;
}

function resizeTextarea(textarea: HTMLTextAreaElement): void {
  textarea.style.height = "auto";
  const computed = window.getComputedStyle(textarea);
  const lineHeight = Number.parseFloat(computed.lineHeight) || 22;
  const padTop = Number.parseFloat(computed.paddingTop) || 0;
  const padBottom = Number.parseFloat(computed.paddingBottom) || 0;
  const singleLineHeight = Math.ceil(lineHeight + padTop + padBottom);
  if (textarea.value.length === 0) {
    textarea.style.height = `${singleLineHeight}px`;
    textarea.style.overflowY = "hidden";
    return;
  }
  const metrics = computeTextareaAutoHeight(
    textarea.scrollHeight,
    lineHeight,
    MAX_TEXTAREA_LINES,
    singleLineHeight,
  );
  textarea.style.height = `${metrics.heightPx}px`;
  textarea.style.overflowY = metrics.shouldScroll ? "auto" : "hidden";
}

function renderAttachments(): void {
  const container = document.getElementById("input-attachments");
  if (!container) return;
  container.hidden = localState.attachments.length === 0;
  container.replaceChildren(
    ...localState.attachments.map((item) =>
      createDraftAttachmentTile(
        {
          filename: item.filename,
          mimeType: item.mimeType,
          load: item.dataBase64
            ? async () => `data:${item.mimeType};base64,${item.dataBase64}`
            : undefined,
        },
        () => {
          localState.attachments = localState.attachments.filter(
            (attachment) => attachment.id !== item.id,
          );
          renderAttachments();
          renderInputPanel();
        },
      ),
    ),
  );
}

function renderInputPanel(): void {
  const model = getDisplayModel();

  const inputRegion = document.getElementById("main-input-region");
  if (inputRegion) {
    // Keep the composer visible for local Research mode on disconnected Mobile;
    // hide it only while the dedicated full-screen Remote Connection page is open.
    inputRegion.hidden = appState.getRemotePageOpen();
  }

  const shell = document.getElementById("input-shell");
  const contextBar = document.getElementById("input-context-bar");
  const projectLabel = document.getElementById("input-project-label");
  const branchBtn = document.getElementById("btn-input-branch") as HTMLButtonElement | null;
  const branchLabel = document.getElementById("input-branch-label");
  const branchChevron = branchBtn?.querySelector<HTMLElement>(".input-context-chip-chevron");
  if (shell && contextBar) {
    shell.classList.toggle("has-context-bar", model.showProjectBranchBar);
    contextBar.hidden = !model.showProjectBranchBar;
    if (projectLabel) {
      projectLabel.textContent = model.projectName;
    }
    if (branchLabel) {
      branchLabel.textContent = model.branchName;
    }
    if (branchBtn) {
      branchBtn.disabled = !model.hasGitRepo;
      branchBtn.classList.toggle("is-no-repo", !model.hasGitRepo);
      branchBtn.setAttribute(
        "data-tooltip",
        model.hasGitRepo ? "Switch Git branch" : "Not a Git repository",
      );
      if (!model.hasGitRepo) {
        branchBtn.removeAttribute("title");
      } else {
        branchBtn.setAttribute("title", "Switch Git branch");
      }
    }
    if (branchChevron) {
      branchChevron.hidden = !model.hasGitRepo;
    }
  }

  const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
  if (textarea) {
    textarea.placeholder = model.placeholderText;
    if (textarea.value !== localState.draftText) {
      textarea.value = localState.draftText;
    }
    resizeTextarea(textarea);
  }

  const voiceBtn = document.getElementById("btn-input-voice");
  const voiceIcon = document.getElementById("icon-input-voice");
  const voiceBars = document.getElementById("voice-freq-bars");
  if (voiceBtn && voiceIcon) {
    voiceBtn.classList.toggle("is-listening", model.isVoiceListening);
    voiceBtn.setAttribute("aria-pressed", String(model.isVoiceListening));
    voiceBtn.setAttribute(
      "data-tooltip",
      model.isVoiceListening ? "Stop voice input" : (voiceErrorTooltip ?? "Voice input"),
    );
    voiceIcon.hidden = model.isVoiceListening;
    voiceIcon.classList.toggle("is-listening", model.isVoiceListening);
    if (voiceBars) {
      voiceBars.hidden = !model.isVoiceListening;
    }
  }

  const sendBtn = document.getElementById("btn-input-send") as HTMLButtonElement | null;
  const sendIcon = document.getElementById("icon-input-send");
  if (sendBtn && sendIcon) {
    const sideQuestion = parseSideQuestionPrompt(localState.draftText) !== null;
    const compactCommand = parseCompactSlashCommand(localState.draftText) !== null;
    const stopping = model.isStreaming && !sideQuestion;
    const hasDraft = localState.draftText.trim().length > 0 || localState.attachments.length > 0;
    sendBtn.disabled = !model.canSubmit || (!stopping && pendingAttachmentReads > 0);
    sendBtn.classList.toggle("is-streaming", stopping);
    sendBtn.classList.toggle("is-ready", model.canSubmit && !stopping);
    sendBtn.setAttribute(
      "aria-label",
      sideQuestion
        ? "Open Side Question"
        : compactCommand && !stopping
          ? "Compact conversation"
          : stopping
            ? "Stop response"
            : "Send message",
    );
    sendBtn.setAttribute(
      "data-tooltip",
      sideQuestion
        ? "Open Side Question (Enter)"
        : compactCommand && !stopping
          ? !model.activeSession || !localState.draftHasUserMessage
            ? "Nothing to compact yet"
            : !model.hasSelectedModel
              ? "Select a model before compacting"
              : "Compact conversation (Enter)"
          : stopping
            ? "Stop generation"
            : hasDraft && !model.hasSelectedModel
              ? "Select a model before sending"
              : "Send message (Enter)",
    );
    sendIcon.classList.toggle("icon-input-stop", stopping);
    sendIcon.classList.toggle("icon-input-send", !stopping);
  }

  const autoApproveBtn = document.getElementById("btn-input-auto-approve");
  const autoApproveIcon = document.getElementById("icon-input-auto-approve");
  if (autoApproveBtn && autoApproveIcon) {
    autoApproveBtn.hidden = !model.showAutoApproveButton;
    autoApproveBtn.classList.toggle("active", model.autoApproveEnabled);
    autoApproveBtn.setAttribute("aria-pressed", String(model.autoApproveEnabled));
    autoApproveBtn.setAttribute("data-tooltip", model.autoApproveTooltip);
    autoApproveBtn.setAttribute("aria-label", model.autoApproveTooltip);
    autoApproveIcon.classList.toggle("icon-input-auto-approve-on", model.autoApproveEnabled);
    autoApproveIcon.classList.toggle("icon-input-auto-approve-off", !model.autoApproveEnabled);
  }

  const contextIndicator = document.getElementById("input-context-indicator");
  const contextProgress = document.getElementById("input-context-ring-progress");
  if (contextIndicator && contextProgress) {
    contextIndicator.setAttribute("data-tooltip", model.contextMetrics.tooltipText);
    contextIndicator.setAttribute("aria-label", model.contextMetrics.tooltipText);
    contextIndicator.classList.toggle("is-unconfigured", !model.contextMetrics.isConfigured);
    contextIndicator.classList.toggle("is-warning", model.contextMetrics.isWarning);
    contextIndicator.classList.toggle("is-critical", model.contextMetrics.isCritical);
    contextProgress.setAttribute("stroke-dasharray", model.contextMetrics.strokeDasharray);
    contextProgress.setAttribute(
      "stroke-dashoffset",
      String(model.contextMetrics.strokeDashoffset),
    );
  }

  const modelBtn = document.getElementById("btn-input-model");
  const modelProviderIcon = document.getElementById("input-model-provider-icon");
  const modelNameEl = document.getElementById("input-model-name");
  const modelReasoningEl = document.getElementById("input-model-reasoning");
  if (modelBtn) {
    modelBtn.classList.toggle("is-unconfigured", !model.hasSelectedModel);
  }
  if (modelProviderIcon) {
    modelProviderIcon.hidden = !model.hasSelectedModel;
    modelProviderIcon.className = model.hasSelectedModel
      ? `input-provider-icon ${model.providerIconClass}`
      : "input-provider-icon";
  }
  if (modelNameEl) {
    modelNameEl.textContent = model.modelLabel;
  }
  if (modelReasoningEl) {
    modelReasoningEl.hidden = !model.showReasoningLabel;
    modelReasoningEl.textContent = model.showReasoningLabel ? model.reasoningLabel : "";
  }
}

async function syncSessionContext(sessionId: string | null): Promise<void> {
  if (!sessionId) {
    lastLoadedContextSessionId = null;
    localState.draftHasUserMessage = false;
    localState.usedInputTokens = 0;
    // Leave local limit at 0 for drafts so buildInputDisplayModel reads the active mode's model limit.
    localState.contextWindowLimit = 0;
    renderInputPanel();
    return;
  }

  if (lastLoadedContextSessionId === sessionId) {
    return;
  }
  lastLoadedContextSessionId = sessionId;

  try {
    const bundle = await getSessionContextIpc(sessionId);
    if (appState.getActiveSessionId() !== sessionId) {
      return;
    }
    localState.draftHasUserMessage = bundle.messages.some((m) => m.role === "user");
    localState.usedInputTokens = bundle.context?.last_input_tokens ?? 0;
    const bundleLimit = bundle.context?.context_window_limit ?? 0;
    localState.contextWindowLimit =
      bundleLimit > 0 ? bundleLimit : appState.getSelectedModel(bundle.mode).contextWindowLimit;
    localState.compactionThresholdRatio =
      bundle.context?.compaction_threshold_ratio ??
      appState.getBehaviorPreferences().compactionThresholdRatio;
    renderInputPanel();
  } catch (err) {
    console.warn("[InputPanel] Failed to sync session context:", err);
  }
}

async function syncWorkspaceBranches(workspaceDir: string | null): Promise<void> {
  if (!workspaceDir || appState.getActiveMode() !== "work") {
    lastLoadedBranchWorkspace = null;
    localState.availableBranches = [];
    appState.setActiveBranchName(null);
    return;
  }
  if (lastLoadedBranchWorkspace === workspaceDir) {
    return;
  }
  lastLoadedBranchWorkspace = workspaceDir;
  localState.availableBranches = [];
  appState.setActiveBranchName(null);

  try {
    const res = await listWorkspaceBranchesIpc(workspaceDir);
    if (getDisplayModel().resolvedWorkspaceDir !== workspaceDir) {
      return;
    }
    const isGitRepo = res.is_git_repo ?? (res.branches.length > 0 || Boolean(res.current_branch));
    if (!isGitRepo || !res.current_branch) {
      localState.availableBranches = [];
      appState.setActiveBranchName(null);
    } else {
      localState.availableBranches = res.branches;
      appState.setActiveBranchName(res.current_branch);
    }
    renderInputPanel();
  } catch (err) {
    console.warn("[InputPanel] Failed to load workspace branches:", err);
  }
}

function loadProviderCatalog(): Promise<void> {
  const run = async (): Promise<void> => {
    try {
      const result = await listProvidersIpc();
      localState.providers = result.providers;

      const applyModeDefault = (mode: SessionMode, providerId: string, modelId: string): void => {
        const current = appState.getSelectedModel(mode);
        const defaultProvider = result.providers.find((p) => p.id === providerId && p.configured);
        const defaultEntry =
          defaultProvider?.models.find((m) => m.id === modelId) ?? defaultProvider?.models[0];
        if (defaultEntry && defaultProvider) {
          appState.setSelectedModel(mode, {
            provider: defaultProvider.id,
            model: defaultEntry.id,
            modelLabel: defaultEntry.label,
            reasoning: current.reasoning,
            contextWindowLimit: defaultEntry.context_window,
          });
          return;
        }

        // Preserve an existing selection only if its provider is still configured with that model.
        const existingProvider = result.providers.find(
          (p) => p.id === current.provider && p.configured,
        );
        const existingEntry = existingProvider?.models.find((m) => m.id === current.model);
        if (existingEntry) {
          return;
        }

        // Fall back to the first configured provider's first model so direct prompt sending works
        // out-of-the-box even if mode defaults point to an unconfigured provider.
        const fallbackProvider = result.providers.find((p) => p.configured && p.models.length > 0);
        const fallbackModel = fallbackProvider?.models[0];
        if (fallbackProvider && fallbackModel) {
          appState.setSelectedModel(mode, {
            provider: fallbackProvider.id,
            model: fallbackModel.id,
            modelLabel: fallbackModel.label,
            reasoning: current.reasoning,
            contextWindowLimit: fallbackModel.context_window,
          });
          return;
        }

        appState.setSelectedModel(mode, {
          provider: "",
          model: "",
          modelLabel: "",
          reasoning: current.reasoning,
          contextWindowLimit: 0,
        });
      };

      applyModeDefault(
        "research",
        result.defaults.research_provider,
        result.defaults.research_model,
      );
      applyModeDefault("work", result.defaults.work_provider, result.defaults.work_model);
      renderInputPanel();
    } catch (err) {
      console.warn("[InputPanel] Failed to load provider catalog:", err);
      if (appState.getHostKind() === "chrome" && localState.providers.length === 0) {
        void showActionDialog({
          title: "Couldn't load models",
          message: err instanceof Error ? err.message : String(err),
          options: [],
        });
      }
    }
  };

  const task = run().finally(() => {
    if (providerCatalogPromise === task) {
      providerCatalogPromise = null;
    }
  });
  providerCatalogPromise = task;
  return task;
}

async function addFilesToDraft(files: FileList | File[]): Promise<void> {
  const status = document.getElementById("input-attachment-status");
  if (status) status.textContent = "";
  pendingAttachmentReads++;
  renderInputPanel();
  try {
    const results = await Promise.allSettled(
      Array.from(files, async (file) => ({
        id: `att_${attachmentSeq++}`,
        filename: file.name,
        mimeType: file.type || "application/octet-stream",
        sizeBytes: file.size,
        isImage: file.type.startsWith("image/"),
        dataBase64: await readDraftAttachment(file),
      })),
    );
    for (const result of results) {
      if (result.status === "fulfilled") localState.attachments.push(result.value);
      else if (status) status.textContent = String(result.reason);
    }
  } finally {
    pendingAttachmentReads--;
    renderAttachments();
    renderInputPanel();
  }
}

/** Append browser context to the same editable draft used for regular prompts. */
export function appendBrowserComment(comment: string): boolean {
  if (isConnectorSession(getDisplayModel().activeSession)) return false;
  const separator = localState.draftText.trim() ? "\n\n" : "";
  localState.draftText += separator + comment;
  const textarea = document.querySelector<HTMLTextAreaElement>("#prompt-textarea");
  if (textarea) {
    textarea.value = localState.draftText;
    textarea.focus();
    textarea.setSelectionRange(textarea.value.length, textarea.value.length);
  }
  renderInputPanel();
  return true;
}

/** Queue an actual image attachment, so the normal send/remove flow owns it. */
export function appendBrowserScreenshot(dataBase64: string, sizeBytes: number): boolean {
  if (
    isConnectorSession(getDisplayModel().activeSession) ||
    sizeBytes <= 0 ||
    sizeBytes > DRAFT_ATTACHMENT_LIMIT
  )
    return false;
  localState.attachments.push({
    id: `att_${attachmentSeq++}`,
    filename: "browser-screenshot.png",
    mimeType: "image/png",
    sizeBytes,
    isImage: true,
    dataBase64,
  });
  renderAttachments();
  renderInputPanel();
  document.querySelector<HTMLTextAreaElement>("#prompt-textarea")?.focus();
  return true;
}

async function submitPrompt(): Promise<void> {
  if (pendingAttachmentReads) return;
  const sidePrompt = parseSideQuestionPrompt(localState.draftText);
  if (sidePrompt !== null) {
    const model = getDisplayModel();
    if (!model.canSubmit || isConnectorSession(model.activeSession)) return;
    dismissInputPopovers();
    localState.draftText = "";
    const textarea = document.querySelector<HTMLTextAreaElement>("#prompt-textarea");
    if (textarea) textarea.value = "";
    renderInputPanel();
    openSideQuestion(sidePrompt);
    return;
  }
  const compactPrompt = parseCompactSlashCommand(localState.draftText);
  if (compactPrompt !== null) {
    const model = getDisplayModel();
    const sessionId = appState.getActiveSessionId();
    if (
      isSubmittingPrompt ||
      model.isStreaming ||
      isConnectorSession(model.activeSession) ||
      !sessionId ||
      !localState.draftHasUserMessage ||
      !model.hasSelectedModel
    ) {
      return;
    }
    const previousDraft = localState.draftText;
    dismissInputPopovers();
    voiceController.stop();
    localState.draftText = "";
    localState.isVoiceListening = false;
    const textarea = document.querySelector<HTMLTextAreaElement>("#prompt-textarea");
    if (textarea) textarea.value = "";
    appState.setActiveStreamingSessionId(sessionId);
    renderInputPanel();
    isSubmittingPrompt = true;
    try {
      await compactSessionIpc({
        session_id: sessionId,
        instructions: compactPrompt || undefined,
        provider: model.providerId,
        model: model.modelId,
      });
    } catch (err) {
      console.warn("[InputPanel] Compaction failed:", err);
      appState.setActiveStreamingSessionId(null);
      if (appState.getActiveSessionId() === sessionId) {
        localState.draftText ||= previousDraft;
        if (textarea && !textarea.value) textarea.value = localState.draftText;
        void showActionDialog({
          title: "Couldn't compact conversation",
          message: err instanceof Error ? err.message : String(err),
          options: [],
        });
      }
      renderInputPanel();
    } finally {
      isSubmittingPrompt = false;
    }
    return;
  }
  if (isSubmittingPrompt) {
    return;
  }

  let model = getDisplayModel();
  if (model.isStreaming && appState.getActiveSessionId()) {
    try {
      await cancelSessionTurnIpc(appState.getActiveSessionId()!);
      appState.setActiveStreamingSessionId(null);
    } catch (err) {
      console.warn("[InputPanel] Cancel turn failed:", err);
      if (appState.getActiveStreamingSessionId()) {
        void showActionDialog({
          title: "Couldn't stop the response",
          message: err instanceof Error ? err.message : String(err),
          options: [],
        });
      }
    }
    return;
  }

  const draftText = localState.draftText;
  const draftAttachments = localState.attachments.slice();
  const mcp = model.activeMode === "work" ? parseMcpSlashPrompt(draftText) : null;
  let text = mcp?.text ?? draftText.trim();
  const attachments: SessionSendAttachment[] = localState.attachments.map((item) => ({
    filename: item.filename,
    mime_type: item.mimeType,
    size_bytes: item.sizeBytes,
    data_base64: item.dataBase64,
  }));

  if (!text && attachments.length === 0) {
    return;
  }

  // Attach the last 200 lines of terminal output when the user mentions `@terminal`.
  if (hasTerminalMention(text) && (model.hostKind === "desktop" || model.hostKind === "vscode")) {
    let tail: { text: string; lineCount: number } | null = null;
    if (model.hostKind === "desktop") {
      tail = readActiveTerminalTail(200, 16_000);
      if (!tail) {
        void showActionDialog({
          title: "No terminal output available",
          message:
            "Open a terminal in the right sidebar and run a command before mentioning @terminal.",
          options: [],
        });
        return;
      }
    } else {
      try {
        const snap = await readVsCodeTerminalRecentIpc(200);
        if (snap.text.trim().length > 0) {
          tail = { text: snap.text, lineCount: snap.lineCount };
        } else {
          void showActionDialog({
            title: "No terminal output captured",
            message: snap.shellIntegrationActive
              ? "Run a command in VS Code's integrated terminal before mentioning @terminal."
              : "VS Code shell integration has not emitted output yet. Run a command in a shell-integration-enabled terminal and try again.",
            options: [],
          });
          return;
        }
      } catch (err) {
        void showActionDialog({
          title: "Couldn't read VS Code terminal",
          message: err instanceof Error ? err.message : String(err),
          options: [],
        });
        return;
      }
    }
    text = `${text}\n\n<terminal_output lines="${tail.lineCount}">\n\`\`\`\n${tail.text}\n\`\`\`\n</terminal_output>`;
  }

  isSubmittingPrompt = true;
  try {
    // If the user submits immediately on startup before `provider.list` finishes, wait for it
    // instead of bouncing with "Select a model before sending".
    if (!model.hasSelectedModel && providerCatalogPromise) {
      await providerCatalogPromise;
      model = getDisplayModel();
    }

    if (!model.hasSelectedModel) {
      // Guide the user to pick a configured model rather than sending an empty provider/model ID.
      const modelBtn = document.getElementById("btn-input-model");
      if (modelBtn && localState.providers.some((p) => p.configured && p.models.length > 0)) {
        toggleInputPopover(
          "model",
          modelBtn,
          model,
          localState.availableBranches,
          localState.providers,
          getPopoverCallbacks(),
        );
      }
      return;
    }

    // Only read-only MCP connector sessions block user composer input; `null` (direct startup
    // prompt before any session exists) must proceed to lazy session creation below.
    if (isConnectorSession(model.activeSession)) {
      return;
    }

    dismissInputPopovers();

    let sessionId = appState.getActiveSessionId();
    if (!sessionId) {
      const mode = appState.getActiveMode();
      const workspace = mode === "research" ? null : appState.getActiveWorkspaceDir();
      const created = await createSessionIpc(mode, workspace);
      sessionId = created.id;
      lastLoadedContextSessionId = sessionId;

      voiceController.stop();
      localState.draftText = "";
      emitLiveDraft("", true);
      localState.attachments = [];
      localState.draftHasUserMessage = true;
      localState.isVoiceListening = false;
      renderAttachments();

      // Activate the new transcript before publishing its first optimistic turn.
      appState.selectSession(created.id, created.workspace_dir);
      notifyUserPromptSubmitted(sessionId, text, attachments);
      appState.setActiveStreamingSessionId(sessionId);
    } else {
      voiceController.stop();
      localState.draftText = "";
      emitLiveDraft("", true);
      localState.attachments = [];
      localState.draftHasUserMessage = true;
      localState.isVoiceListening = false;
      renderAttachments();

      notifyUserPromptSubmitted(sessionId, text, attachments);
      appState.setActiveStreamingSessionId(sessionId);
    }

    renderInputPanel();

    try {
      await sendSessionMessageIpc({
        session_id: sessionId,
        text,
        attachments: attachments.length > 0 ? attachments : undefined,
        provider: model.providerId,
        model: model.modelId,
        reasoning_effort: model.reasoningEffort,
        auto_approve: model.autoApproveEnabled,
        mcp_server_id: mcp?.serverId,
      });
    } catch (err) {
      console.warn("[InputPanel] Send message failed:", err);
      const wasStreaming = appState.getActiveStreamingSessionId() === sessionId;
      if (wasStreaming) appState.setActiveStreamingSessionId(null);
      if (mcp && appState.getActiveSessionId() === sessionId) {
        // The host rejected this selection before recording the message.
        localState.draftText ||= draftText;
        localState.attachments = [...draftAttachments, ...localState.attachments];
        renderAttachments();
        void refreshSessionMessages(sessionId);
        void showActionDialog({
          title: "Couldn't load MCP tools",
          message: err instanceof Error ? err.message : String(err),
          options: [],
        });
      } else if (wasStreaming && appState.getActiveSessionId() === sessionId) {
        messagesState.applySessionEvent(sessionId, {
          type: "Error",
          message: err instanceof Error ? err.message : String(err),
        });
      }
      renderInputPanel();
      return;
    }
    void refreshSidebarContent();
  } catch (err) {
    void showActionDialog({
      title: "Couldn't send prompt",
      message: err instanceof Error ? err.message : String(err),
      options: [],
    });
  } finally {
    isSubmittingPrompt = false;
  }
}

function getPopoverCallbacks(): InputPopoverCallbacks {
  return {
    onSelectWorkspace: (workspaceDir: string) => {
      const activeId = appState.getActiveSessionId();
      const activeSession = getDisplayModel().activeSession;
      appState.setActiveWorkspaceDir(workspaceDir);
      if (
        activeId &&
        activeSession &&
        activeSession.mode === "work" &&
        activeSession.connector_id === null &&
        activeSession.message_count === 0
      ) {
        void moveSessionIpc(activeId, workspaceDir)
          .then(() => refreshSidebarContent())
          .catch((err) => console.warn("[InputPanel] Move workspace failed:", err));
      }
      lastLoadedBranchWorkspace = null;
      void syncWorkspaceBranches(workspaceDir);
    },
    onSelectBranch: (branchName: string) => {
      const workspaceDir = getDisplayModel().resolvedWorkspaceDir;
      if (!workspaceDir) {
        return;
      }
      void checkoutWorkspaceBranchIpc(workspaceDir, branchName)
        .then((res) => {
          appState.setActiveBranchName(res.current_branch);
        })
        .catch((err) => {
          console.warn("[InputPanel] Branch checkout failed:", err);
        });
    },
    onTriggerFilePicker: () => {
      const picker = document.getElementById("input-file-picker") as HTMLInputElement | null;
      picker?.click();
    },
    onInsertPrefix: (prefix: "@" | "/") => {
      const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
      if (!textarea) {
        return;
      }
      const needsSpace = localState.draftText.length > 0 && !/\s$/.test(localState.draftText);
      localState.draftText = `${localState.draftText}${needsSpace ? " " : ""}${prefix}`;
      textarea.value = localState.draftText;
      textarea.focus();
      const end = textarea.value.length;
      textarea.setSelectionRange(end, end);
      renderInputPanel();
      syncTriggerPopoverFromTextarea(textarea);
    },
    onApplyTriggerCompletion: (match: InputTriggerMatch, insertion: string) => {
      const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
      if (!textarea) {
        return;
      }
      const before = localState.draftText.slice(0, match.startIndex);
      const after = localState.draftText.slice(match.endIndex);
      localState.draftText = `${before}${insertion}${after}`;
      textarea.value = localState.draftText;
      const nextCursor = before.length + insertion.length;
      textarea.focus();
      textarea.setSelectionRange(nextCursor, nextCursor);
      renderInputPanel();
    },
    onSelectModel: (
      providerId: string,
      modelId: string,
      modelLabel: string,
      contextWindowLimit: number,
    ) => {
      const mode = appState.getActiveMode();
      const current = appState.getSelectedModel(mode);
      appState.setSelectedModel(mode, {
        provider: providerId,
        model: modelId,
        modelLabel,
        reasoning: current.reasoning,
        contextWindowLimit,
      });
      // Always update the displayed context window limit when the user switches models,
      // even if this running session already has `usedInputTokens > 0`.
      applySelectedModelContextLimit(localState, contextWindowLimit);
      renderInputPanel();

      // Refresh live provider metadata (falling back to models.json on backend if omitted).
      void fetchModelMetadataIpc(providerId, modelId)
        .then((meta) => {
          const latest = appState.getSelectedModel(mode);
          if (latest.provider !== providerId || latest.model !== modelId) {
            return;
          }
          appState.setSelectedModel(mode, {
            ...latest,
            contextWindowLimit: meta.context_window,
          });
          applySelectedModelContextLimit(localState, meta.context_window);
          renderInputPanel();
        })
        .catch(() => {});
    },
    onSelectReasoning: (effort: ReasoningEffort) => {
      const mode = appState.getActiveMode();
      const current = appState.getSelectedModel(mode);
      appState.setSelectedModel(mode, {
        ...current,
        reasoning: effort,
      });
      renderInputPanel();
    },
  };
}

// Keep the existing command menu interactive while the host gathers descriptions.
let slashCatalog: Awaited<ReturnType<typeof listMcpServersIpc>> = [];
let slashCatalogRequest: Promise<void> | null = null;

function syncTriggerPopoverFromTextarea(
  textarea: HTMLTextAreaElement,
  refreshCatalog = true,
): void {
  const cursor = textarea.selectionStart ?? textarea.value.length;
  const match = detectInputTrigger(textarea.value, cursor);
  if (!match) {
    if (isTriggerPopoverOpen()) {
      dismissInputPopovers();
    }
    return;
  }
  const anchor = document.getElementById("input-pill") ?? textarea;
  const model = getDisplayModel();
  const includeMcp =
    model.activeMode === "work" &&
    match.trigger === "/" &&
    !textarea.value.slice(0, match.startIndex).trim();
  const opening = !isTriggerPopoverOpen();
  if (includeMcp && opening) slashCatalog = [];
  showTriggerPopover(
    match.trigger === "/" ? "slash" : "mention",
    anchor,
    model,
    match,
    getPopoverCallbacks(),
    includeMcp ? slashCatalog : [],
  );
  if (includeMcp && opening && refreshCatalog && !slashCatalogRequest) {
    slashCatalogRequest = listMcpServersIpc()
      .then((servers) => {
        slashCatalog = servers;
      })
      .catch(() => {
        slashCatalog = [];
      })
      .finally(() => {
        slashCatalogRequest = null;
        if (isTriggerPopoverOpen() && document.activeElement === textarea) {
          syncTriggerPopoverFromTextarea(textarea, false);
        }
      });
  }
}

function setupInputControls(host: HostKind): void {
  const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
  const filePicker = document.getElementById("input-file-picker") as HTMLInputElement | null;
  const attachBtn = document.getElementById("btn-input-attach");
  const projectBtn = document.getElementById("btn-input-project");
  const branchBtn = document.getElementById("btn-input-branch");
  const voiceBtn = document.getElementById("btn-input-voice");
  const sendBtn = document.getElementById("btn-input-send");
  const autoApproveBtn = document.getElementById("btn-input-auto-approve");
  const modelBtn = document.getElementById("btn-input-model");
  const inputPill = document.getElementById("input-pill");
  const inputRegion = document.getElementById("main-input-region");
  const inputShell = document.getElementById("input-shell");

  textarea?.addEventListener("input", () => {
    localState.draftText = textarea.value;
    renderInputPanel();
    syncTriggerPopoverFromTextarea(textarea);
    emitLiveDraft(textarea.value, textarea.value.length === 0);
  });

  textarea?.addEventListener("focus", () => {
    if (!suppressRemoteInputEmit && remoteInputEmitter) {
      remoteInputEmitter({ kind: "focus_composer" });
    }
  });

  textarea?.addEventListener("click", (event) => {
    event.stopPropagation();
    syncTriggerPopoverFromTextarea(textarea);
  });

  textarea?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (handleTriggerPopoverKeydown(event)) {
      return;
    }
    // On desktop/VS Code/Chrome, Enter submits unless Shift is held (or IME composing).
    if (host !== "mobile" && event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      void submitPrompt();
    }
  });

  // Drag-and-drop media and files onto the input panel
  if (inputRegion) {
    let dragDepth = 0;
    const setDragOver = (active: boolean) => {
      inputShell?.classList.toggle("is-drag-over", active);
      inputPill?.classList.toggle("is-drag-over", active);
    };

    inputRegion.addEventListener("dragenter", (event: DragEvent) => {
      if (!event.dataTransfer?.types.includes("Files")) {
        return;
      }
      event.preventDefault();
      dragDepth += 1;
      setDragOver(true);
    });

    inputRegion.addEventListener("dragover", (event: DragEvent) => {
      if (!event.dataTransfer?.types.includes("Files")) {
        return;
      }
      event.preventDefault();
      if (event.dataTransfer) {
        event.dataTransfer.dropEffect = "copy";
      }
      setDragOver(true);
    });

    inputRegion.addEventListener("dragleave", () => {
      dragDepth = Math.max(0, dragDepth - 1);
      if (dragDepth === 0) {
        setDragOver(false);
      }
    });

    inputRegion.addEventListener("drop", (event: DragEvent) => {
      const files = event.dataTransfer?.files;
      dragDepth = 0;
      setDragOver(false);
      if (files && files.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        void addFilesToDraft(files);
      }
    });
  }

  textarea?.addEventListener("paste", (event: ClipboardEvent) => {
    const files = event.clipboardData?.files;
    if (files && files.length > 0) {
      event.preventDefault();
      void addFilesToDraft(files);
    }
  });

  inputPill?.addEventListener("click", (event) => {
    if (event.target === inputPill) {
      textarea?.focus();
    }
  });

  filePicker?.addEventListener("change", () => {
    if (filePicker.files && filePicker.files.length > 0) {
      void addFilesToDraft(filePicker.files);
      filePicker.value = "";
    }
  });

  attachBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    const model = getDisplayModel();
    toggleInputPopover(
      "attach",
      attachBtn,
      model,
      localState.availableBranches,
      localState.providers,
      getPopoverCallbacks(),
    );
    emitLivePopoverState();
  });

  projectBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    const model = getDisplayModel();
    toggleInputPopover(
      "project",
      projectBtn,
      model,
      localState.availableBranches,
      localState.providers,
      getPopoverCallbacks(),
    );
    emitLivePopoverState();
  });

  branchBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    const model = getDisplayModel();
    if (!model.hasGitRepo || localState.availableBranches.length === 0) {
      return;
    }
    toggleInputPopover(
      "branch",
      branchBtn,
      model,
      localState.availableBranches,
      localState.providers,
      getPopoverCallbacks(),
    );
    emitLivePopoverState();
  });

  if (voiceBtn) {
    let barsWrap = document.getElementById("voice-freq-bars");
    if (!barsWrap) {
      barsWrap = document.createElement("span");
      barsWrap.id = "voice-freq-bars";
      barsWrap.className = "voice-freq-bars";
      barsWrap.setAttribute("aria-hidden", "true");
      barsWrap.hidden = true;
      for (let i = 0; i < 4; i += 1) {
        const bar = document.createElement("span");
        bar.className = "voice-freq-bar";
        barsWrap.appendChild(bar);
      }
      voiceBtn.appendChild(barsWrap);
    }

    voiceBtn.addEventListener("click", () => {
      voiceErrorTooltip = null;
      void voiceController.toggle(
        {
          getBaseText: () => localState.draftText,
          onTranscript: (nextText) => {
            localState.draftText = nextText;
            renderInputPanel();
          },
          onListeningChange: (listening) => {
            localState.isVoiceListening = listening;
            renderInputPanel();
          },
          onFrequencyFrame: (levels) => {
            const bars = barsWrap?.querySelectorAll<HTMLElement>(".voice-freq-bar");
            if (!bars) {
              return;
            }
            levels.forEach((level, idx) => {
              const bar = bars[idx];
              if (bar) {
                bar.style.transform = `scaleY(${level})`;
              }
            });
          },
          onError: (msg) => {
            console.warn("[VoiceInput]", msg);
            voiceErrorTooltip = msg;
            voiceBtn.setAttribute("data-tooltip", msg);
          },
        },
        host,
      );
    });
  }

  sendBtn?.addEventListener("click", () => {
    void submitPrompt();
  });

  autoApproveBtn?.addEventListener("click", () => {
    appState.toggleAutoApprove();
  });

  modelBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    const model = getDisplayModel();
    toggleInputPopover(
      "model",
      modelBtn,
      model,
      localState.availableBranches,
      localState.providers,
      getPopoverCallbacks(),
    );
    emitLivePopoverState();
  });
}

function setupRpcListeners(host: HostKind): void {
  const rpc = getRpc();

  if (host === "chrome") {
    rpc.onNotification<{ message: string }>("chrome.native_disconnected", ({ message }) => {
      const sessionId = appState.getActiveStreamingSessionId();
      if (!sessionId) return;
      appState.setActiveStreamingSessionId(null);
      if (appState.getActiveSessionId() === sessionId) {
        messagesState.applySessionEvent(sessionId, { type: "Error", message });
      }
      renderInputPanel();
    });
  }

  rpc.onNotification<SessionEventNotification>("session.event", (payload) => {
    const activeId = appState.getActiveSessionId();
    if (!activeId || payload.session_id !== activeId) {
      return;
    }

    switch (payload.event.type) {
      case "TokenUsageUpdated":
        localState.usedInputTokens = payload.event.input_tokens;
        localState.contextWindowLimit = payload.event.context_window_limit;
        renderInputPanel();
        break;
      case "CompactionOccurred":
        localState.usedInputTokens = payload.event.tokens_after;
        renderInputPanel();
        break;
      case "Done":
      case "Cancelled":
      case "Error":
        if (appState.getActiveStreamingSessionId() === payload.session_id) {
          appState.setActiveStreamingSessionId(null);
        }
        renderInputPanel();
        break;
      default:
        break;
    }
  });

  rpc.onNotification<StorageChangedNotification>("storage.changed", (payload) => {
    if (payload.scopes.includes("config")) {
      void loadProviderCatalog();
    }
    if (payload.scopes.includes("session") || payload.scopes.includes("index")) {
      const activeId = appState.getActiveSessionId();
      if (activeId) {
        lastLoadedContextSessionId = null;
        void syncSessionContext(activeId);
      }
    }
  });
}

/** Initializes the cross-surface Main Content Input Panel inside `#content-pane`. */
export function initInputPanel(host: HostKind): void {
  setupInputControls(host);
  setupRpcListeners(host);
  renderAttachments();
  renderInputPanel();

  void loadProviderCatalog();

  appState.subscribe((snapshot) => {
    const activeSession =
      snapshot.activeSessionId !== null
        ? (sidebarState.getSessions().find((s) => s.id === snapshot.activeSessionId) ?? null)
        : null;
    if (snapshot.activeSessionId === null) {
      localState.draftHasUserMessage = false;
    } else if (activeSession) {
      localState.draftHasUserMessage = activeSession.message_count > 0;
    }

    renderInputPanel();
    void syncSessionContext(snapshot.activeSessionId);
    void syncWorkspaceBranches(getDisplayModel().resolvedWorkspaceDir);
  });

  sidebarState.subscribe(() => {
    renderInputPanel();
    void syncWorkspaceBranches(getDisplayModel().resolvedWorkspaceDir);
  });

  window.addEventListener("click", () => {
    dismissInputPopovers();
  });

  window.addEventListener("resize", () => {
    dismissInputPopovers();
    const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
    if (textarea) {
      resizeTextarea(textarea);
    }
  });

  window.addEventListener("keydown", (event: KeyboardEvent) => {
    handleInputPopoverKeydown(event);
  });

  // Focus the prompt composer on launch for Desktop, VS Code, and Chrome so users can type
  // and submit prompts immediately without clicking New Conversation first.
  if (host !== "mobile" && !appState.getSettingsOpen()) {
    const textarea = document.getElementById("prompt-textarea") as HTMLTextAreaElement | null;
    textarea?.focus();
  }
}
