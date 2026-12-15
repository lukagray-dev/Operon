/**
 * Pure State Manager for the Right Sidebar Side Question Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/side-question/state.ts`).
 *
 * Manages per-tab ephemeral Side Question threads (`tabId -> thread`), draft text,
 * automatic concise thread titles (`Side Question: <Topic>`), and clean formatting.
 * Kept 100% DOM-free so thread creation, submission, and title derivation can be
 * thoroughly unit-tested in Node.
 */

import {
  UNSELECTED_MODEL_LABEL,
  formatReasoningLabel,
  resolveProviderIconClass,
} from "../../../main-content/input/state.js";
import type { SelectedModelConfig } from "../../../shared/state.js";
import type { SideQuestionDisplayModel, SideQuestionThread, SideQuestionTurn } from "./types.js";

type SideQuestionListener = () => void;

const DEFAULT_SIDE_QUESTION_TITLE = "New Side Question";

/** Derives a crisp, human-readable Side Question title from the first prompt. */
export function deriveSideQuestionTitle(rawPrompt: string): string {
  const clean = rawPrompt.replace(/\s+/g, " ").trim();
  if (!clean) {
    return DEFAULT_SIDE_QUESTION_TITLE;
  }

  const lower = clean.toLowerCase();
  if (/^(hi|hello|hey|yo|good\s+(morning|afternoon|evening))[\s!?.]*$/i.test(lower)) {
    return "General Greeting";
  }

  const clipped = clean.length > 36 ? `${clean.slice(0, 33).trimEnd()}...` : clean;
  return clipped.charAt(0).toUpperCase() + clipped.slice(1);
}

/** Formats turn age cleanly (`just now`, `2m ago`, etc.). */
export function formatRelativeAge(timestampMs: number, nowMs: number = Date.now()): string {
  const deltaSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (deltaSec < 45) {
    return "just now";
  }
  const mins = Math.floor(deltaSec / 60);
  if (mins < 60) {
    return `${mins}m ago`;
  }
  const hours = Math.floor(mins / 60);
  if (hours < 24) {
    return `${hours}h ago`;
  }
  return `${Math.floor(hours / 24)}d ago`;
}

class SideQuestionStateManager {
  private readonly threads = new Map<string, SideQuestionThread>();
  private turnSeq = 1;
  private isVoiceListening = false;
  private readonly listeners = new Set<SideQuestionListener>();

  /** Ensures a thread record exists for `tabId` and returns a defensive clone. */
  public ensureThread(tabId: string): SideQuestionThread {
    let existing = this.threads.get(tabId);
    if (!existing) {
      existing = {
        tabId,
        title: DEFAULT_SIDE_QUESTION_TITLE,
        hasPrompted: false,
        turns: [],
        draftText: "",
      };
      this.threads.set(tabId, existing);
    }
    return this.cloneThread(existing);
  }

  public getThread(tabId: string): SideQuestionThread | null {
    const existing = this.threads.get(tabId);
    return existing ? this.cloneThread(existing) : null;
  }

  public setDraftText(tabId: string, text: string): void {
    this.ensureThread(tabId);
    const thread = this.threads.get(tabId)!;
    if (thread.draftText === text) {
      return;
    }
    thread.draftText = text;
    this.notify();
  }

  public appendDraftToken(tabId: string, token: string): void {
    this.ensureThread(tabId);
    const thread = this.threads.get(tabId)!;
    const needsSpace =
      thread.draftText.length > 0 && !/\s$/.test(thread.draftText) && !/^\s/.test(token);
    thread.draftText = `${thread.draftText}${needsSpace ? " " : ""}${token}`;
    this.notify();
  }

  public setVoiceListening(listening: boolean): void {
    if (this.isVoiceListening === listening) {
      return;
    }
    this.isVoiceListening = listening;
    this.notify();
  }

  public getVoiceListening(): boolean {
    return this.isVoiceListening;
  }

  /**
   * Submits a side question inside `tabId` without touching the main session timeline.
   * Transitions the thread from `New Side Question` -> `Side Question: <Topic>` on the
   * first prompt while preparing the turn for live streaming integration.
   */
  public submitPrompt(
    tabId: string,
    rawPrompt: string,
    contextExcerpt?: string,
  ): { turn: SideQuestionTurn; threadTitle: string } | null {
    const prompt = rawPrompt.trim();
    if (!prompt) {
      return null;
    }

    this.ensureThread(tabId);
    const thread = this.threads.get(tabId)!;

    if (!thread.hasPrompted) {
      thread.title = deriveSideQuestionTitle(prompt);
      thread.hasPrompted = true;
    }

    const createdTurn: SideQuestionTurn = {
      id: `sq_turn_${this.turnSeq++}`,
      prompt,
      responseMarkdown:
        "Side question captured without interrupting the main conversation. Live ephemeral model streaming will attach here during backend wiring.",
      status: "completed",
      createdAtMs: Date.now(),
      contextExcerpt: contextExcerpt?.trim() || undefined,
    };

    thread.turns.push(createdTurn);
    thread.draftText = "";
    this.notify();

    return {
      turn: { ...createdTurn },
      threadTitle: thread.title,
    };
  }

  /** Re-runs an earlier prompt turn as a fresh turn in the current thread. */
  public retryTurn(tabId: string, turnId: string): SideQuestionTurn | null {
    const thread = this.threads.get(tabId);
    if (!thread) {
      return null;
    }
    const found = thread.turns.find((t) => t.id === turnId);
    if (!found) {
      return null;
    }
    const result = this.submitPrompt(tabId, found.prompt, found.contextExcerpt);
    return result ? result.turn : null;
  }

  /** Clears all turns in `tabId` and returns it to the empty `New Side Question` state. */
  public clearThread(tabId: string): void {
    const existing = this.threads.get(tabId);
    if (!existing) {
      return;
    }
    existing.title = DEFAULT_SIDE_QUESTION_TITLE;
    existing.hasPrompted = false;
    existing.turns = [];
    existing.draftText = "";
    this.notify();
  }

  public removeThread(tabId: string): void {
    if (this.threads.delete(tabId)) {
      this.notify();
    }
  }

  public reset(): void {
    this.threads.clear();
    this.isVoiceListening = false;
    this.notify();
  }

  public buildDisplayModel(
    tabId: string,
    selectedModel: SelectedModelConfig,
  ): SideQuestionDisplayModel {
    const thread = this.ensureThread(tabId);
    const secondTopbarTitle = thread.hasPrompted
      ? `Side Question: ${thread.title}`
      : DEFAULT_SIDE_QUESTION_TITLE;

    return {
      tabId,
      threadTitle: thread.title,
      secondTopbarTitle,
      hasPrompted: thread.hasPrompted,
      turns: thread.turns,
      draftText: thread.draftText,
      canSend: thread.draftText.trim().length > 0,
      modelLabel: selectedModel.modelLabel || selectedModel.model || UNSELECTED_MODEL_LABEL,
      providerId: selectedModel.provider || "",
      reasoningLabel: selectedModel.model ? formatReasoningLabel(selectedModel.reasoning) : "",
      isVoiceListening: this.isVoiceListening,
    };
  }

  public subscribe(listener: SideQuestionListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private cloneThread(thread: SideQuestionThread): SideQuestionThread {
    return {
      ...thread,
      turns: thread.turns.map((turn) => ({ ...turn })),
    };
  }

  private notify(): void {
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export const sideQuestionState = new SideQuestionStateManager();
export { resolveProviderIconClass };
