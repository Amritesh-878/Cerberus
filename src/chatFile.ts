import { invoke } from "@tauri-apps/api/core";

import type { TabId } from "./tree";

/** About where Claude Code starts to struggle to load a chat again. */
export const BIG_CHAT_BYTES = 100 * 1024 * 1024;

/** A resumed `claude` that exits this soon, before it reported anything, failed to start. */
export const START_FAIL_MS = 60_000;

/** The tab's chat and its file's size in bytes, read from its metadata only. */
export interface ChatSize {
  chat: string;
  bytes: number;
}

/** `null` when the tab has no chat file on its account. */
export function chatSize(tab: TabId): Promise<ChatSize | null> {
  return invoke<ChatSize | null>("tab_chat_size", { tab });
}

/** The tab's next start is a new chat in its folder and account; the old chat stays on disk. */
export function newChat(tab: TabId): Promise<void> {
  return invoke("tab_new_chat", { tab });
}

function sizeText(bytes: number): string {
  return `${String(Math.round(bytes / (1024 * 1024)))} MB`;
}

/** What the tab says once a resume failed twice in a row. */
export function resumeFailedText(
  bytes: number | null,
  program = "Claude Code",
): string {
  const big =
    bytes !== null && bytes >= BIG_CHAT_BYTES
      ? ` Its file is ${sizeText(bytes)}, which may be too big to load.`
      : "";
  return `${program} couldn't resume this chat.${big}`;
}

/** The one-time note for a chat past the size; `undefined` below it. */
export function bigChatNote(bytes: number | null): string | undefined {
  if (bytes === null || bytes < BIG_CHAT_BYTES) return undefined;
  return `This chat is ${sizeText(bytes)}. Compact it or start a new one soon; very large chats can fail to resume.`;
}
