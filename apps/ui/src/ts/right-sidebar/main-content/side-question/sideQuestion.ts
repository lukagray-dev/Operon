/**
 * Right Sidebar Side Question Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/side-question/sideQuestion.ts`).
 *
 * Implements the Side Question experience shown in the reference screenshots:
 * - Empty State: centered subtle icon + `"Ask a side question without interrupting the main conversation"`.
 * - Active Thread: right-aligned user prompt cards with relative timestamp + Copy/Redo,
 *   paired with left-aligned Markdown-rendered assistant replies (`liveMarkdownRenderer`).
 * - Bottom Liquid Glass Composer Pill: `"Ask anything, @ to mention, / for actions"`,
 *   `+` helper button, synced Work model selector popover, voice input button, and submit CTA.
 */

import { listProvidersIpc } from "../../../main-content/input/ipc.js";
import {
  computeTextareaAutoHeight,
  formatReasoningLabel,
} from "../../../main-content/input/state.js";
import { WebViewVoiceController } from "../../../main-content/input/voice.js";
import {
  copyTextToClipboard,
  renderMarkdownIntoElement,
} from "../../../main-content/messages/markdown/markdown.js";
import { appState } from "../../../shared/state.js";
import type { ProviderInfo, ReasoningEffort } from "../../../shared/types.js";
import { rightSidebarState } from "../../state.js";
import { sendSideQuestionIpc } from "./ipc.js";
import { formatRelativeAge, resolveProviderIconClass, sideQuestionState } from "./state.js";
import type { SideQuestionDisplayModel, SideQuestionTurn } from "./types.js";

const sideVoiceController = new WebViewVoiceController();
let modelPopoverEl: HTMLElement | null = null;
let cachedProviders: ProviderInfo[] = [];

function createIcon(iconClass: string): HTMLSpanElement {
  const icon = document.createElement("span");
  icon.className = `ui-icon ${iconClass}`;
  icon.setAttribute("aria-hidden", "true");
  return icon;
}

/** Dismisses any floating model selector popover inside the Side Question panel. */
export function dismissSideQuestionPopovers(): void {
  if (modelPopoverEl) {
    modelPopoverEl.remove();
    modelPopoverEl = null;
  }
}

function resizeSideTextarea(textarea: HTMLTextAreaElement): void {
  textarea.style.height = "auto";
  const computed = typeof getComputedStyle === "function" ? getComputedStyle(textarea) : null;
  const lineHeight = computed ? Number.parseFloat(computed.lineHeight) || 20 : 20;
  const { heightPx, shouldScroll } = computeTextareaAutoHeight(
    textarea.scrollHeight,
    lineHeight,
    5.5,
    22,
  );
  textarea.style.height = `${heightPx}px`;
  textarea.style.overflowY = shouldScroll ? "auto" : "hidden";
}

function dispatchSideQuestionTurn(
  tabId: string,
  submitted: { turn: SideQuestionTurn; threadTitle: string },
): void {
  rightSidebarState.updateTabTitle(tabId, submitted.threadTitle);
  const selected = appState.getSelectedModel("work");
  void sendSideQuestionIpc({
    sessionId: appState.getActiveSessionId(),
    prompt: submitted.turn.prompt,
    provider: selected.provider,
    model: selected.model,
    reasoning: selected.reasoning,
    contextExcerpt: submitted.turn.contextExcerpt,
  })
    .then((res) => {
      sideQuestionState.completeTurn(tabId, submitted.turn.id, res.response_markdown, res.title);
      if (res.title && res.title.trim()) {
        rightSidebarState.updateTabTitle(tabId, res.title.trim());
      }
    })
    .catch((err) => {
      sideQuestionState.failTurn(
        tabId,
        submitted.turn.id,
        err instanceof Error ? err.message : String(err),
      );
    });
}

function handleSubmitSideQuestion(tabId: string): void {
  const thread = sideQuestionState.getThread(tabId);
  const draft = thread?.draftText ?? "";
  const submitted = sideQuestionState.submitPrompt(tabId, draft);
  if (!submitted) {
    return;
  }
  dispatchSideQuestionTurn(tabId, submitted);
}

async function openModelPickerPopover(anchorBtn: HTMLButtonElement): Promise<void> {
  if (modelPopoverEl) {
    dismissSideQuestionPopovers();
    return;
  }

  if (cachedProviders.length === 0) {
    try {
      const res = await listProvidersIpc();
      cachedProviders = res.providers ?? [];
    } catch {
      cachedProviders = [];
    }
  }

  const selected = appState.getSelectedModel("work");
  const pop = document.createElement("div");
  pop.className = "side-question-model-popover";
  pop.setAttribute("role", "listbox");
  pop.setAttribute("aria-label", "Select Side Question Model");

  const configuredProviders = cachedProviders.filter((p) => p.configured && p.models.length > 0);
  if (configuredProviders.length === 0) {
    const empty = document.createElement("div");
    empty.className = "side-question-popover-empty";
    empty.textContent = "No configured providers available.";
    pop.appendChild(empty);
  } else {
    for (const provider of configuredProviders) {
      const groupTitle = document.createElement("div");
      groupTitle.className = "side-question-popover-group";
      groupTitle.textContent = provider.label;
      pop.appendChild(groupTitle);

      for (const modelInfo of provider.models) {
        const isCurrent = selected.provider === provider.id && selected.model === modelInfo.id;
        const opt = document.createElement("button");
        opt.type = "button";
        opt.className = `side-question-popover-item ${isCurrent ? "is-selected" : ""}`;

        const icon = document.createElement("span");
        icon.className = `input-provider-icon ${resolveProviderIconClass(provider.id)}`;
        icon.setAttribute("aria-hidden", "true");
        const label = document.createElement("span");
        label.textContent = modelInfo.label || modelInfo.id;

        opt.append(icon, label);
        opt.addEventListener("click", (event) => {
          event.stopPropagation();
          appState.setSelectedModel("work", {
            provider: provider.id,
            model: modelInfo.id,
            modelLabel: modelInfo.label || modelInfo.id,
            reasoning: selected.reasoning || ("low" as ReasoningEffort),
            contextWindowLimit: modelInfo.context_window || selected.contextWindowLimit || 200000,
          });
          dismissSideQuestionPopovers();
        });
        pop.appendChild(opt);
      }
    }
  }

  pop.addEventListener("click", (event) => {
    event.stopPropagation();
  });

  document.body.appendChild(pop);
  modelPopoverEl = pop;

  const anchorRect = anchorBtn.getBoundingClientRect();
  const popRect = pop.getBoundingClientRect();
  const margin = 8;
  const left = Math.max(
    margin,
    Math.min(window.innerWidth - (popRect.width || 240) - margin, anchorRect.left),
  );
  const top = Math.max(margin, anchorRect.top - (popRect.height || 220) - 8);
  pop.style.left = `${Math.round(left)}px`;
  pop.style.top = `${Math.round(top)}px`;
}

function buildTurnNodes(tabId: string, turns: readonly SideQuestionTurn[]): DocumentFragment {
  const frag = document.createDocumentFragment();

  for (const turn of turns) {
    const turnWrap = document.createElement("div");
    turnWrap.className = "side-question-turn";
    turnWrap.dataset.turnId = turn.id;

    // 1. Right-aligned User Question Bubble
    const userGroup = document.createElement("div");
    userGroup.className = "side-question-user-group";

    const bubble = document.createElement("div");
    bubble.className = "side-question-user-bubble";

    if (turn.contextExcerpt) {
      const originChip = document.createElement("div");
      originChip.className = "side-question-origin-chip";
      originChip.textContent = `Started from "${turn.contextExcerpt}"`;
      bubble.appendChild(originChip);
    }

    const promptText = document.createElement("div");
    promptText.className = "side-question-user-text";
    promptText.textContent = turn.prompt;
    bubble.appendChild(promptText);

    userGroup.appendChild(bubble);

    const userMeta = document.createElement("div");
    userMeta.className = "side-question-user-meta";

    const timeEl = document.createElement("span");
    timeEl.className = "side-question-time";
    timeEl.textContent = formatRelativeAge(turn.createdAtMs);
    userMeta.appendChild(timeEl);

    const copyPromptBtn = document.createElement("button");
    copyPromptBtn.type = "button";
    copyPromptBtn.className = "side-question-meta-btn";
    copyPromptBtn.title = "Copy prompt";
    copyPromptBtn.setAttribute("aria-label", "Copy prompt");
    copyPromptBtn.appendChild(createIcon("icon-right-sidebar-copy"));
    copyPromptBtn.addEventListener("click", () => {
      void copyTextToClipboard(turn.prompt);
    });
    userMeta.appendChild(copyPromptBtn);

    const retryBtn = document.createElement("button");
    retryBtn.type = "button";
    retryBtn.className = "side-question-meta-btn";
    retryBtn.title = "Ask again";
    retryBtn.setAttribute("aria-label", "Ask again");
    retryBtn.appendChild(createIcon("icon-right-sidebar-redo"));
    retryBtn.addEventListener("click", () => {
      const retried = sideQuestionState.retryTurn(tabId, turn.id);
      if (retried) {
        dispatchSideQuestionTurn(tabId, retried);
      }
    });
    userMeta.appendChild(retryBtn);

    userGroup.appendChild(userMeta);
    turnWrap.appendChild(userGroup);

    // 2. Left-aligned Assistant Reply (Pending, Error, or Markdown)
    const assistantWrap = document.createElement("div");
    assistantWrap.className = "side-question-assistant";

    if (turn.status === "pending") {
      const thinkingEl = document.createElement("div");
      thinkingEl.className = "side-question-status-note";
      thinkingEl.textContent = "Thinking...";
      assistantWrap.appendChild(thinkingEl);
    } else if (turn.status === "error") {
      const errEl = document.createElement("div");
      errEl.className = "side-question-error-note";
      errEl.textContent = turn.responseMarkdown;
      assistantWrap.appendChild(errEl);
    } else {
      const markdownEl = document.createElement("div");
      markdownEl.className = "markdown-body side-question-markdown";
      renderMarkdownIntoElement(markdownEl, turn.responseMarkdown, { renderMath: true });
      assistantWrap.appendChild(markdownEl);
    }

    turnWrap.appendChild(assistantWrap);
    frag.appendChild(turnWrap);
  }

  return frag;
}

/**
 * Renders the Side Question view inside `#right-sidebar-main`.
 * Preserves textarea focus and cursor selection across draft typing updates.
 */
export function renderSideQuestionView(container: HTMLElement, tabId: string): void {
  const model: SideQuestionDisplayModel = sideQuestionState.buildDisplayModel(
    tabId,
    appState.getSelectedModel("work"),
  );

  let shell = container.querySelector<HTMLElement>(".side-question-shell");
  if (!shell || shell.dataset.tabId !== tabId) {
    container.replaceChildren();
    shell = document.createElement("div");
    shell.className = "side-question-shell";
    shell.dataset.tabId = tabId;

    const body = document.createElement("div");
    body.className = "side-question-body";
    shell.appendChild(body);

    // Bottom Composer Dock mirroring `main-content/input` (`.input-pill` + `.input-footer`)
    const composerDock = document.createElement("div");
    composerDock.className = "side-question-composer-dock";

    const composerShell = document.createElement("div");
    composerShell.className = "input-shell";

    const pill = document.createElement("div");
    pill.className = "input-pill";

    const mainRow = document.createElement("div");
    mainRow.className = "input-main-row";

    const mentionBtn = document.createElement("button");
    mentionBtn.type = "button";
    mentionBtn.className = "input-icon-btn";
    mentionBtn.title = "Insert @ reference";
    mentionBtn.setAttribute("aria-label", "Insert @ reference");
    mentionBtn.appendChild(createIcon("icon-input-attach"));
    mentionBtn.addEventListener("click", () => {
      sideQuestionState.appendDraftToken(tabId, "@");
      textarea.focus();
    });

    const textarea = document.createElement("textarea");
    textarea.id = "side-question-textarea";
    textarea.className = "prompt-textarea";
    textarea.rows = 1;
    textarea.placeholder = "Ask anything, @ to mention, / for actions";
    textarea.setAttribute("aria-label", "Ask a side question");
    textarea.spellcheck = true;

    textarea.addEventListener("input", () => {
      resizeSideTextarea(textarea);
      sideQuestionState.setDraftText(tabId, textarea.value);
    });

    textarea.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault();
        handleSubmitSideQuestion(tabId);
      }
    });

    const trailingActions = document.createElement("div");
    trailingActions.className = "input-trailing-actions";

    const micBtn = document.createElement("button");
    micBtn.id = "btn-side-question-voice";
    micBtn.type = "button";
    micBtn.className = "input-icon-btn";
    micBtn.title = "Voice input";
    micBtn.setAttribute("aria-label", "Voice input");
    micBtn.setAttribute("aria-pressed", "false");
    micBtn.appendChild(createIcon("icon-input-voice"));
    micBtn.addEventListener("click", () => {
      void sideVoiceController.toggle(
        {
          getBaseText: () => sideQuestionState.getThread(tabId)?.draftText ?? "",
          onTranscript: (nextText) => {
            sideQuestionState.setDraftText(tabId, nextText);
          },
          onListeningChange: (listening) => {
            sideQuestionState.setVoiceListening(listening);
          },
          onFrequencyFrame: () => {
            // Steady active state in Side Question composer.
          },
          onError: () => {
            sideQuestionState.setVoiceListening(false);
          },
        },
        appState.getHostKind(),
      );
    });

    const sendBtn = document.createElement("button");
    sendBtn.id = "btn-side-question-send";
    sendBtn.type = "button";
    sendBtn.className = "input-send-btn";
    sendBtn.title = "Send side question (Enter)";
    sendBtn.setAttribute("aria-label", "Send side question");
    sendBtn.appendChild(createIcon("icon-input-send"));
    sendBtn.addEventListener("click", () => {
      handleSubmitSideQuestion(tabId);
    });

    trailingActions.append(micBtn, sendBtn);
    mainRow.append(mentionBtn, textarea, trailingActions);
    pill.appendChild(mainRow);
    composerShell.appendChild(pill);

    // Matching Input Footer (`Disclaimer` left + `[provider icon] Model Name Level v` right)
    const footer = document.createElement("div");
    footer.className = "input-footer";

    const disclaimer = document.createElement("span");
    disclaimer.className = "input-disclaimer";
    disclaimer.textContent = "Side question stays off main thread.";

    const footerControls = document.createElement("div");
    footerControls.className = "input-footer-controls";

    const modelBtn = document.createElement("button");
    modelBtn.id = "btn-side-question-model";
    modelBtn.type = "button";
    modelBtn.className = "input-model-btn";
    modelBtn.setAttribute("aria-haspopup", "listbox");
    modelBtn.title = "Select model";
    modelBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      void openModelPickerPopover(modelBtn);
    });
    footerControls.appendChild(modelBtn);

    footer.append(disclaimer, footerControls);
    composerShell.appendChild(footer);
    composerDock.appendChild(composerShell);
    shell.appendChild(composerDock);
    container.appendChild(shell);
  }

  // Update Body (Empty State vs Thread Turns) only when turn state changes
  // so typing inside the composer never interrupts text selection or scroll.
  const bodyEl = shell.querySelector<HTMLElement>(".side-question-body");
  if (bodyEl) {
    const signature =
      model.turns.length === 0
        ? "empty"
        : model.turns.map((t) => `${t.id}:${t.status}:${t.responseMarkdown.length}`).join("|");
    if (bodyEl.dataset.turnsSignature !== signature) {
      bodyEl.dataset.turnsSignature = signature;
      if (model.turns.length === 0) {
        const emptyWrap = document.createElement("div");
        emptyWrap.className = "side-question-empty";
        emptyWrap.appendChild(createIcon("icon-right-sidebar-side-question"));

        const caption = document.createElement("p");
        caption.className = "side-question-empty-text";
        caption.textContent = "Ask a side question without interrupting the main conversation";
        emptyWrap.appendChild(caption);

        bodyEl.replaceChildren(emptyWrap);
      } else {
        const threadList = document.createElement("div");
        threadList.className = "side-question-thread-list";
        threadList.appendChild(buildTurnNodes(tabId, model.turns));
        bodyEl.replaceChildren(threadList);
        bodyEl.scrollTop = bodyEl.scrollHeight;
      }
    }
  }

  // Sync Textarea value without clobbering active typing cursor unless reset
  const textareaEl = shell.querySelector<HTMLTextAreaElement>("#side-question-textarea");
  if (textareaEl && textareaEl.value !== model.draftText) {
    textareaEl.value = model.draftText;
    resizeSideTextarea(textareaEl);
  }

  // Sync Model Pill content matching `main-content/input`
  const modelBtn = shell.querySelector<HTMLButtonElement>("#btn-side-question-model");
  if (modelBtn) {
    modelBtn.replaceChildren();
    if (model.providerId) {
      const provIcon = document.createElement("span");
      provIcon.className = `input-provider-icon ${resolveProviderIconClass(model.providerId)}`;
      provIcon.setAttribute("aria-hidden", "true");
      modelBtn.appendChild(provIcon);
    }
    const nameSpan = document.createElement("span");
    nameSpan.className = "input-model-name";
    nameSpan.textContent = model.modelLabel;
    modelBtn.appendChild(nameSpan);

    if (model.reasoningLabel) {
      const levelSpan = document.createElement("span");
      levelSpan.className = "input-model-reasoning";
      levelSpan.textContent = model.reasoningLabel || formatReasoningLabel("low");
      modelBtn.appendChild(levelSpan);
    }

    const chevron = createIcon("icon-input-chevron-down");
    chevron.classList.add("input-model-chevron");
    modelBtn.appendChild(chevron);
  }

  // Sync Voice & Send Button states matching `main-content/input`
  const micBtn = shell.querySelector<HTMLButtonElement>("#btn-side-question-voice");
  if (micBtn) {
    micBtn.classList.toggle("active", model.isVoiceListening);
    micBtn.setAttribute("aria-pressed", String(model.isVoiceListening));
  }

  const sendBtn = shell.querySelector<HTMLButtonElement>("#btn-side-question-send");
  if (sendBtn) {
    sendBtn.disabled = !model.canSend;
    sendBtn.classList.toggle("is-ready", model.canSend);
  }
}
