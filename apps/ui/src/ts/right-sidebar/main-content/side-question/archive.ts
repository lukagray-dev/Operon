/** Shared Side Chats list for the sidebar landing page and session overview. */
import { listSideChatsIpc } from "./ipc.js";
import type { SideChatSummary } from "./types.js";

const chats = new Map<string, SideChatSummary>();
const listeners = new Set<() => void>();

export function getSideChats(): SideChatSummary[] {
  return [...chats.values()].sort((a, b) => b.updated_at_ms - a.updated_at_ms);
}

export function onSideChatArchiveChange(listener: () => void): void {
  listeners.add(listener);
}

export function rememberSideChat(chat: SideChatSummary): void {
  chats.set(chat.thread_id, chat);
  for (const listener of listeners) listener();
}

export function forgetSideChat(id: string): void {
  if (chats.delete(id)) for (const listener of listeners) listener();
}

export async function loadSideChatArchive(): Promise<void> {
  const result = await listSideChatsIpc();
  for (const chat of result.chats) {
    if (!chats.has(chat.thread_id)) chats.set(chat.thread_id, chat);
  }
  for (const listener of listeners) listener();
}
