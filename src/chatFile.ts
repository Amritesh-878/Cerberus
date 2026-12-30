import { invoke } from "@tauri-apps/api/core";

import type { TabId } from "./tree";

/** From here a failed resume names the size: 2.1.358 loads 400 MB, but an older Claude Code crashed on 157 MB. */
const BIG_CHAT_BYTES = 100 * 1024 * 1024;

/** A resumed `claude` that exits this soon, before it reported anything, failed to start. */
export const START_FAIL_MS = 60_000;

/** The size of the tab's chat file in bytes, from its metadata only; `null` when it has none on its account. */
export function chatSize(tab: TabId): Promise<number | null> {
  return invoke<number | null>("tab_chat_size", { tab });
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
