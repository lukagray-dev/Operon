/**
 * Pure, DOM-free Transcript Mapper & Streaming Messages State Manager
 * (`apps/ui/src/ts/main-content/messages/shared/state.ts`).
 *
 * Maps canonical `SessionBundle` messages (`docs/SYSTEM-PROMPT-AND-SESSIONS.md`)
 * into UI conversation items and applies incremental `session.event` streaming
 * deltas with fine-grained listener callbacks for 60fps DOM updates.
 */

import { appState } from "../../../shared/state.js";
import type {
  MessageFeedbackValue,
  SessionBundle,
  SessionEventPayload,
  SessionMessage,
  SourceEntry,
  TodoItem,
} from "../../../shared/types.js";
import { getToolFriendlyTitle } from "../asistant/work-group/work-group.js";
import type { WorkGroupData, WorkGroupToolItem } from "../asistant/work-group/types.js";
import type {
  AskQuestionData,
  AssistantTurnBlock,
  CompactionPillData,
  UiAssistantTurn,
  UiCompactionItem,
  UiConversationItem,
  UserAttachmentBadge,
} from "./types.js";

/** Formats an ISO timestamp into a concise local time label (e.g. `15:14`). */
export function formatMessageTimestamp(iso: string): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function getOrAppendWorkGroup(blocks: AssistantTurnBlock[]): {
  index: number;
  data: WorkGroupData;
} {
  const lastIdx = blocks.length - 1;
  if (lastIdx >= 0 && blocks[lastIdx].kind === "work_group") {
    return {
      index: lastIdx,
      data: (blocks[lastIdx] as { kind: "work_group"; data: WorkGroupData }).data,
    };
  }
  const wg: WorkGroupData = {
    items: [],
    is_active: false,
    is_expanded: false,
    elapsed_secs: 0,
  };
  blocks.push({ kind: "work_group", data: wg });
  return { index: blocks.length - 1, data: wg };
}

function extractAskAnswerDisplay(rawContent: string | undefined): string | undefined {
  if (!rawContent) return undefined;
  const trimmed = rawContent.trim();
  if (!trimmed) return undefined;
  if (trimmed.startsWith("=== User Answer ===")) {
    const selectedLine = trimmed.split(/\r?\n/).find((line) => line.startsWith("Selected:"));
    if (selectedLine) {
      return selectedLine.slice("Selected:".length).trim();
    }
  }
  return trimmed;
}

function parseToolResultMap(
  messages: SessionMessage[],
): Map<string, Extract<SessionMessage["content"][number], { type: "tool_result" }>> {
  const map = new Map<
    string,
    Extract<SessionMessage["content"][number], { type: "tool_result" }>
  >();
  for (const msg of messages) {
    for (const block of msg.content) {
      if (block.type === "tool_result") {
        map.set(block.tool_use_id, block);
      }
    }
  }
  return map;
}

/**
 * Transforms a canonical `SessionBundle` into chronological `UiConversationItem[]`.
 *
 * Rules:
 * - `kind === "turn_timestamp"` system markers are hidden from the message list.
 * - `kind === "compaction"` checkpoints become expandable `UiCompactionItem` pills.
 * - Consecutive `role: "assistant"` and `role: "tool"` messages within the same
 *   turn are coalesced into one `UiAssistantTurn` with chronological `WorkGroup`,
 *   `AskQuestion`, and `Text` blocks, preserving `work_spans` elapsed seconds.
 */
export function mapSessionBundleToUiItems(bundle: SessionBundle): UiConversationItem[] {
  const resultMap = parseToolResultMap(bundle.messages);
  const items: UiConversationItem[] = [];
  let activeAssistant: UiAssistantTurn | null = null;

  const flushAssistant = (): void => {
    if (!activeAssistant) return;
    for (const block of activeAssistant.blocks) {
      if (block.kind === "work_group" && block.data.elapsed_secs <= 0) {
        let totalMs = 0;
        for (const item of block.data.items) {
          if (item.kind === "tool" && typeof item.duration_ms === "number") {
            totalMs += item.duration_ms;
          }
        }
        block.data.elapsed_secs = Math.max(1, Math.round(totalMs / 1000));
      }
    }
    items.push(activeAssistant);
    activeAssistant = null;
  };

  for (const msg of bundle.messages) {
    if (msg.kind === "turn_timestamp") {
      continue;
    }

    if (msg.kind === "compaction") {
      flushAssistant();
      const rawText = msg.content
        .filter((b): b is { type: "text"; text: string } => b.type === "text")
        .map((b) => b.text)
        .join("\n\n");
      items.push({
        kind: "compaction",
        id: msg.id,
        timestamp: msg.timestamp,
        data: {
          tokens_before: msg.compaction?.tokens_before ?? 0,
          tokens_after: msg.compaction?.tokens_after ?? 0,
          summary: msg.compaction?.summary ?? rawText,
          is_expanded: false,
        },
      });
      continue;
    }

    if (msg.role === "user") {
      flushAssistant();
      const textParts: string[] = [];
      const attachments: UserAttachmentBadge[] = [];
      for (const block of msg.content) {
        if (block.type === "text") {
          textParts.push(block.text);
        } else if (block.type === "media_ref") {
          attachments.push({
            media_id: block.media_id,
            mime_type: block.mime_type,
            filename: block.filename,
            size_bytes: block.size_bytes,
          });
        }
      }
      items.push({
        kind: "user",
        id: msg.id,
        timestamp: msg.timestamp,
        text: textParts.join("\n\n"),
        attachments,
      });
      continue;
    }

    if (msg.role === "tool") {
      // Tool outputs are paired directly onto `tool_use` blocks inside `activeAssistant`.
      continue;
    }

    if (msg.role === "assistant") {
      if (!activeAssistant) {
        activeAssistant = {
          kind: "assistant",
          id: msg.id,
          actionMessageId: msg.id,
          timestamp: msg.timestamp,
          model: msg.model,
          feedback: msg.feedback ?? null,
          citedSourceIndices: msg.cited_source_indices ?? [],
          blocks: [],
        };
      } else {
        activeAssistant.actionMessageId = msg.id;
        activeAssistant.timestamp = msg.timestamp;
        if (msg.model) activeAssistant.model = msg.model;
        if (msg.feedback !== undefined) activeAssistant.feedback = msg.feedback;
        if (msg.cited_source_indices) {
          activeAssistant.citedSourceIndices = msg.cited_source_indices;
        }
      }

      const workSpans = msg.work_spans ?? [];
      let textIndexInMsg = 0;

      msg.content.forEach((block, contentIdx) => {
        if (block.type === "thinking") {
          const { data: wg } = getOrAppendWorkGroup(activeAssistant!.blocks);
          wg.items.push({
            kind: "thinking",
            thinking_text: block.text,
            is_expanded: false,
          });
          return;
        }

        if (block.type === "tool_use") {
          if (block.name === "ask_question") {
            const paired = resultMap.get(block.id);
            const displayAnswer = extractAskAnswerDisplay(paired?.content);
            const rawOpts = Array.isArray(block.input.options)
              ? (block.input.options as unknown[]).map((v) => String(v))
              : [];
            activeAssistant!.blocks.push({
              kind: "ask",
              data: {
                request_id: block.id,
                question: String(block.input.question ?? "Clarification requested"),
                options: rawOpts,
                answer: displayAnswer,
                is_answered: Boolean(displayAnswer && displayAnswer.length > 0),
                subagent_session_id: block.subagent_session_id ?? null,
              },
            });
            return;
          }

          const { data: wg } = getOrAppendWorkGroup(activeAssistant!.blocks);
          const argsJson = JSON.stringify(block.input ?? {});
          const paired = resultMap.get(block.id);
          wg.items.push({
            kind: "tool",
            call_id: block.id,
            tool_name: block.name,
            tool_title: getToolFriendlyTitle(block.name, argsJson),
            tool_args: argsJson,
            tool_result: paired?.content ?? "",
            file_outcomes: paired?.file_outcomes,
            tool_status: paired ? (paired.is_error ? "failed" : "completed") : "completed",
            duration_ms: paired?.duration_ms,
            subagent_session_id: block.subagent_session_id ?? null,
            is_expanded: block.name === "todo_create" || block.name === "todo_update",
          });
          return;
        }

        if (block.type === "text") {
          const matchingSpan =
            workSpans.find((s) => s.before_content_index === contentIdx) ??
            (textIndexInMsg === 0 ? workSpans[0] : undefined);
          if (matchingSpan) {
            // Walk backwards to attach the WorkSpan duration to the preceding WorkGroup,
            // even if an inline `ask_question` block sits between them.
            for (let idx = activeAssistant!.blocks.length - 1; idx >= 0; idx -= 1) {
              const candidate = activeAssistant!.blocks[idx];
              if (candidate.kind === "work_group") {
                if (!candidate.data.span_id) {
                  candidate.data.span_id = matchingSpan.id;
                  candidate.data.elapsed_secs = Math.max(
                    1,
                    Math.round(matchingSpan.duration_ms / 1000),
                  );
                }
                break;
              }
            }
          }
          textIndexInMsg += 1;

          const prev = activeAssistant!.blocks[activeAssistant!.blocks.length - 1];
          if (prev && prev.kind === "text") {
            prev.text = prev.text ? `${prev.text}\n\n${block.text}` : block.text;
          } else {
            activeAssistant!.blocks.push({ kind: "text", text: block.text });
          }
        }
      });
    }
  }

  flushAssistant();
  return items;
}

/** Concatenates visible assistant text blocks for Copy action. */
export function extractAssistantCopyText(turn: UiAssistantTurn): string {
  return turn.blocks
    .filter((b): b is { kind: "text"; text: string } => b.kind === "text")
    .map((b) => b.text)
    .join("\n\n");
}

type FullResetListener = () => void;
type ItemsChangeListener = () => void;
type StreamTextListener = (turnId: string, blockIndex: number, fullBlockText: string) => void;
type StreamWorkGroupListener = (turnId: string, blockIndex: number) => void;
type StreamAskListener = (turnId: string, blockIndex: number, data: AskQuestionData) => void;
type StreamCompactionListener = (item: UiCompactionItem) => void;
type StreamFinishedListener = (turnId: string) => void;

export class MessagesStateManager {
  private sessionId: string | null = null;
  private isLoading = false;
  private isReadOnly = false;
  private items: UiConversationItem[] = [];
  private sources: SourceEntry[] = [];
  private todos: TodoItem[] = [];
  private streamingTurnId: string | null = null;
  private streamStartMs: number | null = null;
  private streamTimer: ReturnType<typeof setInterval> | null = null;
  private streamSeq = 1;

  private readonly fileListeners = new Set<() => void>();
  public onFileMutation(listener: () => void) {
    this.fileListeners.add(listener);
    return () => this.fileListeners.delete(listener);
  }

  private readonly resetListeners = new Set<FullResetListener>();
  private readonly changeListeners = new Set<ItemsChangeListener>();
  private readonly streamTextListeners = new Set<StreamTextListener>();
  private readonly streamWorkGroupListeners = new Set<StreamWorkGroupListener>();
  private readonly streamAskListeners = new Set<StreamAskListener>();
  private readonly streamCompactionListeners = new Set<StreamCompactionListener>();
  private readonly streamFinishedListeners = new Set<StreamFinishedListener>();

  public getSessionId(): string | null {
    return this.sessionId;
  }

  public getIsLoading(): boolean {
    return this.isLoading;
  }

  public getIsReadOnly(): boolean {
    return this.isReadOnly;
  }

  public getItems(): UiConversationItem[] {
    return this.items;
  }

  public getSources(): SourceEntry[] {
    return this.sources;
  }

  public getTodos(): TodoItem[] {
    return this.todos;
  }

  public getSourceMap(): Map<number, SourceEntry> {
    const map = new Map<number, SourceEntry>();
    for (const s of this.sources) {
      map.set(s.index, s);
    }
    return map;
  }

  public getStreamingTurnId(): string | null {
    return this.streamingTurnId;
  }

  public getAssistantTurnById(turnId: string): UiAssistantTurn | undefined {
    const found = this.items.find((it) => it.kind === "assistant" && it.id === turnId);
    return found && found.kind === "assistant" ? found : undefined;
  }

  public setIsLoading(loading: boolean): void {
    if (this.isLoading !== loading) {
      this.isLoading = loading;
      this.notifyChange();
    }
  }

  /** Hydrates the message store from a loaded `SessionBundle`. */
  public loadBundle(bundle: SessionBundle): void {
    this.stopTimer();
    this.sessionId = bundle.id;
    this.isReadOnly = bundle.connector_id !== null;
    this.sources = bundle.sources ?? [];
    this.todos = bundle.todos ?? [];
    this.items = mapSessionBundleToUiItems(bundle);
    this.streamingTurnId = null;
    for (const listener of this.resetListeners) {
      listener();
    }
    this.notifyChange();
  }

  /** Clears all messages (used when returning to Empty State). */
  public clear(): void {
    this.resetTranscript();
    for (const listener of this.resetListeners) listener();
    this.notifyChange();
  }

  private resetTranscript(): void {
    this.stopTimer();
    this.sessionId = null;
    this.isReadOnly = false;
    this.sources = [];
    this.todos = [];
    this.items = [];
    this.streamingTurnId = null;
  }

  /** Appends an optimistic user turn and opens a live streaming assistant turn. */
  public startOptimisticTurn(
    sessionId: string,
    text: string,
    attachments: UserAttachmentBadge[] = [],
  ): string {
    // Never append the first prompt of a new session to a previous transcript.
    if (this.sessionId !== sessionId) this.resetTranscript();
    this.stopTimer();
    this.sessionId = sessionId;
    const nowIso = new Date().toISOString();

    const userTurn: UiConversationItem = {
      kind: "user",
      id: `user_opt_${this.streamSeq++}`,
      timestamp: nowIso,
      text,
      attachments,
    };
    this.items.push(userTurn);

    const turnId = `asst_stream_${this.streamSeq++}`;
    const initialWg: WorkGroupData = {
      items: [],
      is_active: true,
      is_expanded: false,
      elapsed_secs: 0,
    };
    const assistantTurn: UiAssistantTurn = {
      kind: "assistant",
      id: turnId,
      actionMessageId: turnId,
      timestamp: nowIso,
      feedback: null,
      citedSourceIndices: [],
      blocks: [{ kind: "work_group", data: initialWg }],
    };

    this.items.push(assistantTurn);
    this.streamingTurnId = turnId;
    this.streamStartMs = Date.now();

    this.streamTimer = setInterval(() => {
      if (!this.streamingTurnId || !this.streamStartMs) return;
      const active = this.getAssistantTurnById(this.streamingTurnId);
      if (!active) return;
      const elapsed = Math.max(1, Math.floor((Date.now() - this.streamStartMs) / 1000));
      active.blocks.forEach((b, bIdx) => {
        if (b.kind === "work_group" && b.data.is_active) {
          b.data.elapsed_secs = elapsed;
          this.emitStreamWorkGroup(active.id, bIdx);
        }
      });
    }, 1000);
    if (typeof this.streamTimer === "object" && "unref" in this.streamTimer) {
      (this.streamTimer as { unref: () => void }).unref();
    }

    this.notifyChange();
    return turnId;
  }

  /** Replace the visible history from the edited prompt onward once its turn starts. */
  public startOptimisticEdit(
    sessionId: string,
    messageId: string,
    text: string,
    attachments: UserAttachmentBadge[],
  ): void {
    const index = this.items.findIndex((item) => item.kind === "user" && item.id === messageId);
    if (index < 0) return;
    this.items.splice(index);
    this.startOptimisticTurn(sessionId, text, attachments);
    for (const listener of this.resetListeners) listener();
  }

  /** Applies an incoming `session.event` payload to the active streaming turn. */
  public applySessionEvent(sessionId: string, event: SessionEventPayload): void {
    if (this.sessionId && this.sessionId !== sessionId) {
      return;
    }

    if (
      !this.streamingTurnId &&
      event.type !== "Done" &&
      event.type !== "Cancelled" &&
      event.type !== "TurnComplete"
    ) {
      // Lazily open a streaming turn if events arrive without an optimistic start.
      const turnId = `asst_stream_${this.streamSeq++}`;
      this.items.push({
        kind: "assistant",
        id: turnId,
        actionMessageId: turnId,
        timestamp: new Date().toISOString(),
        feedback: null,
        citedSourceIndices: [],
        blocks: [
          {
            kind: "work_group",
            data: { items: [], is_active: true, is_expanded: false, elapsed_secs: 0 },
          },
        ],
      });
      this.streamingTurnId = turnId;
      this.streamStartMs = Date.now();
      this.notifyChange();
    }

    const active = this.streamingTurnId
      ? this.getAssistantTurnById(this.streamingTurnId)
      : undefined;

    switch (event.type) {
      case "WorkSpanTick": {
        if (!active) break;
        const { index, data } = getOrAppendWorkGroup(active.blocks);
        data.span_id = event.span_id;
        data.is_active = true;
        data.elapsed_secs = Math.max(data.elapsed_secs, Math.round(event.duration_ms / 1000));
        this.emitStreamWorkGroup(active.id, index);
        break;
      }

      case "ThinkingDelta": {
        if (!active) break;
        const { index, data } = getOrAppendWorkGroup(active.blocks);
        data.is_active = true;
        const lastItem = data.items[data.items.length - 1];
        if (lastItem && lastItem.kind === "thinking") {
          lastItem.thinking_text += event.text;
        } else {
          data.items.push({
            kind: "thinking",
            thinking_text: event.text,
            is_expanded: false,
          });
        }
        this.emitStreamWorkGroup(active.id, index);
        break;
      }

      case "ToolCallStart": {
        if (!active) break;
        const { index, data } = getOrAppendWorkGroup(active.blocks);
        data.is_active = true;
        const exists = data.items.some((it) => it.kind === "tool" && it.call_id === event.call_id);
        if (!exists) {
          data.items.push({
            kind: "tool",
            call_id: event.call_id,
            tool_name: event.name,
            tool_title: getToolFriendlyTitle(event.name, ""),
            tool_args: "",
            tool_result: "",
            tool_status: "running",
            subagent_session_id: null,
            is_expanded: event.name === "todo_create" || event.name === "todo_update",
          });
          this.emitStreamWorkGroup(active.id, index);
        }
        break;
      }

      case "ToolCallArgsReady": {
        if (!active) break;
        active.blocks.forEach((b, bIdx) => {
          if (b.kind !== "work_group") return;
          const tool = b.data.items.find(
            (it): it is WorkGroupToolItem => it.kind === "tool" && it.call_id === event.call_id,
          );
          if (tool) {
            tool.tool_args = event.args_json;
            tool.tool_title = getToolFriendlyTitle(tool.tool_name, event.args_json);
            this.emitStreamWorkGroup(active.id, bIdx);
          }
        });
        break;
      }

      case "ToolCallProgress": {
        if (!active) break;
        active.blocks.forEach((b, bIdx) => {
          if (b.kind !== "work_group") return;
          const tool = b.data.items.find(
            (it): it is WorkGroupToolItem => it.kind === "tool" && it.call_id === event.call_id,
          );
          if (tool) {
            tool.tool_result = tool.tool_result
              ? `${tool.tool_result}\n${event.message}`
              : event.message;
            this.emitStreamWorkGroup(active.id, bIdx);
          }
        });
        break;
      }

      case "ToolCallResult": {
        if (!active) break;
        active.blocks.forEach((b, bIdx) => {
          if (b.kind !== "work_group") return;
          const tool = b.data.items.find(
            (it): it is WorkGroupToolItem => it.kind === "tool" && it.call_id === event.call_id,
          );
          if (tool) {
            tool.tool_result = event.content;
            tool.file_outcomes = event.file_outcomes;
            if (event.file_outcomes?.some((f) => f.status !== "failed" && f.operation !== "read")) {
              this.fileListeners.forEach((listener) => listener());
            }
            tool.tool_status = event.is_error ? "failed" : "completed";
            tool.duration_ms = event.duration_ms;
            this.emitStreamWorkGroup(active.id, bIdx);
          }
        });
        break;
      }

      case "TodosUpdated": {
        this.todos = event.todos;
        this.notifyChange();
        break;
      }

      case "SubagentSpawned": {
        if (!active) break;
        active.blocks.forEach((b, bIdx) => {
          if (b.kind !== "work_group") return;
          const tool = b.data.items.find(
            (it): it is WorkGroupToolItem => it.kind === "tool" && it.call_id === event.call_id,
          );
          if (tool) {
            tool.subagent_session_id = event.subagent_session_id;
            tool.tool_title = `Subagent: ${event.title}`;
            this.emitStreamWorkGroup(active.id, bIdx);
            // Overview surfaces subscribe to item changes, independent of stream rendering.
            this.notifyChange();
          }
        });
        break;
      }

      case "SubagentCompleted":
      case "SubagentFailed": {
        if (!active) break;
        active.blocks.forEach((b, bIdx) => {
          if (b.kind !== "work_group") return;
          const tool = b.data.items.find(
            (it): it is WorkGroupToolItem => it.kind === "tool" && it.call_id === event.call_id,
          );
          if (tool) {
            tool.tool_status = event.type === "SubagentFailed" ? "failed" : "completed";
            tool.tool_result = event.type === "SubagentFailed" ? event.error : event.summary;
            this.emitStreamWorkGroup(active.id, bIdx);
            this.notifyChange();
          }
        });
        break;
      }

      case "TextDelta": {
        if (!active) break;
        // Close active WorkGroup timer once visible assistant prose begins.
        active.blocks.forEach((b, bIdx) => {
          if (b.kind === "work_group" && b.data.is_active) {
            b.data.is_active = false;
            if (b.data.elapsed_secs <= 0 && this.streamStartMs) {
              b.data.elapsed_secs = Math.max(
                1,
                Math.round((Date.now() - this.streamStartMs) / 1000),
              );
            }
            this.emitStreamWorkGroup(active.id, bIdx);
          }
        });

        let targetIdx = -1;
        let targetTextBlock: { kind: "text"; text: string } | null = null;
        const lastBlock = active.blocks[active.blocks.length - 1];
        if (lastBlock && lastBlock.kind === "text") {
          targetIdx = active.blocks.length - 1;
          targetTextBlock = lastBlock;
        } else {
          const newBlock: AssistantTurnBlock = { kind: "text", text: "" };
          active.blocks.push(newBlock);
          targetIdx = active.blocks.length - 1;
          targetTextBlock = newBlock;
        }

        if (targetTextBlock.text.length === 0 && event.text.trim().length === 0) {
          break;
        }
        targetTextBlock.text += event.text;
        for (const l of this.streamTextListeners) {
          l(active.id, targetIdx, targetTextBlock.text);
        }
        break;
      }

      case "WorkSpanClosed": {
        if (!active) break;
        const secs = Math.max(1, Math.round(event.duration_ms / 1000));
        active.blocks.forEach((b, bIdx) => {
          if (b.kind === "work_group" && (b.data.is_active || b.data.span_id === event.span_id)) {
            b.data.is_active = false;
            b.data.span_id = event.span_id;
            b.data.elapsed_secs = secs;
            this.emitStreamWorkGroup(active.id, bIdx);
          }
        });
        break;
      }

      case "AskQuestion": {
        if (!active) break;
        active.blocks.forEach((b, bIdx) => {
          if (b.kind === "work_group" && b.data.is_active) {
            b.data.is_active = false;
            this.emitStreamWorkGroup(active.id, bIdx);
          }
        });
        const askData: AskQuestionData = {
          request_id: event.request_id,
          question: event.question,
          options: event.options,
          is_answered: false,
          subagent_session_id: event.subagent_session_id ?? null,
        };
        active.blocks.push({ kind: "ask", data: askData });
        const blockIdx = active.blocks.length - 1;
        for (const l of this.streamAskListeners) {
          l(active.id, blockIdx, askData);
        }
        break;
      }

      case "CompactionOccurred": {
        const compactionItem: UiCompactionItem = {
          kind: "compaction",
          id: `cmp_${this.streamSeq++}`,
          timestamp: new Date().toISOString(),
          data: {
            tokens_before: event.tokens_before,
            tokens_after: event.tokens_after,
            summary: event.summary,
            is_expanded: false,
          },
        };
        this.items.push(compactionItem);
        for (const l of this.streamCompactionListeners) {
          l(compactionItem);
        }
        break;
      }

      case "Error": {
        if (active) {
          const textBlock: AssistantTurnBlock = {
            kind: "text",
            text: `> **Error:** ${event.message}`,
          };
          active.blocks.push(textBlock);
          const idx = active.blocks.length - 1;
          for (const l of this.streamTextListeners) {
            l(active.id, idx, textBlock.text);
          }
        }
        this.finishStreamingTurn();
        break;
      }

      case "TurnComplete":
      case "Done":
      case "Cancelled": {
        this.finishStreamingTurn();
        break;
      }

      default:
        break;
    }
  }

  public finishStreamingTurn(): void {
    if (!this.streamingTurnId) return;
    const finishedId = this.streamingTurnId;
    const shouldAutoCollapse = appState.getBehaviorPreferences().autoCollapseReasoningTools;
    const active = this.getAssistantTurnById(finishedId);
    if (active) {
      active.blocks.forEach((b) => {
        if (b.kind === "work_group") {
          b.data.is_active = false;
          if (b.data.elapsed_secs <= 0 && this.streamStartMs) {
            b.data.elapsed_secs = Math.max(1, Math.round((Date.now() - this.streamStartMs) / 1000));
          }
          if (shouldAutoCollapse) {
            b.data.is_expanded = false;
            b.data.items.forEach((item) => {
              item.is_expanded = false;
            });
          }
        }
      });
    }
    this.stopTimer();
    this.streamingTurnId = null;
    for (const l of this.streamFinishedListeners) {
      l(finishedId);
    }
    this.notifyChange();
  }

  public toggleWorkGroupExpanded(turnId: string, blockIdx: number): WorkGroupData | null {
    const turn = this.getAssistantTurnById(turnId);
    const block = turn?.blocks[blockIdx];
    if (!turn || !block || block.kind !== "work_group") {
      return null;
    }
    block.data.is_expanded = !block.data.is_expanded;
    this.emitStreamWorkGroup(turnId, blockIdx);
    return block.data;
  }

  public toggleWorkGroupItemExpanded(
    turnId: string,
    blockIdx: number,
    itemIdx: number,
  ): WorkGroupData | null {
    const turn = this.getAssistantTurnById(turnId);
    const block = turn?.blocks[blockIdx];
    if (!turn || !block || block.kind !== "work_group") {
      return null;
    }
    const item = block.data.items[itemIdx];
    if (!item) {
      return null;
    }
    item.is_expanded = !item.is_expanded;
    this.emitStreamWorkGroup(turnId, blockIdx);
    return block.data;
  }

  public toggleCompactionExpanded(compactionId: string): CompactionPillData | null {
    const item = this.items.find((it) => it.kind === "compaction" && it.id === compactionId);
    if (!item || item.kind !== "compaction") {
      return null;
    }
    item.data.is_expanded = !item.data.is_expanded;
    return item.data;
  }

  public resolveAskQuestion(requestId: string, answer: string): void {
    for (const item of this.items) {
      if (item.kind !== "assistant") continue;
      for (const block of item.blocks) {
        if (block.kind === "ask" && block.data.request_id === requestId) {
          block.data.answer = answer;
          block.data.is_answered = true;
          this.notifyChange();
          return;
        }
      }
    }
  }

  public setTurnFeedback(turnId: string, feedback: MessageFeedbackValue): void {
    const turn = this.getAssistantTurnById(turnId);
    if (!turn) return;
    turn.feedback = feedback;
    this.notifyChange();
  }

  public onFullReset(listener: FullResetListener): () => void {
    this.resetListeners.add(listener);
    return () => this.resetListeners.delete(listener);
  }

  public subscribe(listener: ItemsChangeListener): () => void {
    this.changeListeners.add(listener);
    return () => this.changeListeners.delete(listener);
  }

  public onStreamText(listener: StreamTextListener): () => void {
    this.streamTextListeners.add(listener);
    return () => this.streamTextListeners.delete(listener);
  }

  public onStreamWorkGroup(listener: StreamWorkGroupListener): () => void {
    this.streamWorkGroupListeners.add(listener);
    return () => this.streamWorkGroupListeners.delete(listener);
  }

  public onStreamAsk(listener: StreamAskListener): () => void {
    this.streamAskListeners.add(listener);
    return () => this.streamAskListeners.delete(listener);
  }

  public onStreamCompaction(listener: StreamCompactionListener): () => void {
    this.streamCompactionListeners.add(listener);
    return () => this.streamCompactionListeners.delete(listener);
  }

  public onStreamFinished(listener: StreamFinishedListener): () => void {
    this.streamFinishedListeners.add(listener);
    return () => this.streamFinishedListeners.delete(listener);
  }

  public resetForTests(): void {
    this.clear();
  }

  private emitStreamWorkGroup(turnId: string, blockIdx: number): void {
    for (const l of this.streamWorkGroupListeners) {
      l(turnId, blockIdx);
    }
  }

  private stopTimer(): void {
    if (this.streamTimer !== null) {
      clearInterval(this.streamTimer);
      this.streamTimer = null;
    }
    this.streamStartMs = null;
  }

  private notifyChange(): void {
    for (const l of this.changeListeners) {
      l();
    }
  }
}

export const messagesState = new MessagesStateManager();
