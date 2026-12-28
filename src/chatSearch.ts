import { Channel, invoke } from "@tauri-apps/api/core";

import type { AccountId } from "./accounts";
import type { Mark } from "./fuzzy";
import { addProject, type ProjectId, type TabId, type Tree } from "./tree";

/** One chat the core found; its text came from the transcript and stays in the dialog. */
export interface FoundChat {
  id: string;
  /** The program it belongs to; an Antigravity chat has no account and its folder isn't known. */
  cli: "claude" | "agy";
  account: AccountId | null;
  title: string;
  folder: string | null;
  folderExists: boolean;
  /** Milliseconds since the epoch of its last message. */
  last: number;
  /** Its list: a name match, every word in its text, or "Close matches" when nothing had every word. */
  group: "name" | "text" | "close";
  /** Higher is better within its group. */
  score: number;
  /** What matched: the title, the folder's name, or the snippet. */
  place: "title" | "folder" | "text";
  /** Character ranges of `place` to highlight: start and length. */
  marks: Mark[];
  snippet: string | null;
  /** A tab that already has this chat. */
  openIn: TabId | null;
}

export type FindBatch =
  | { kind: "found"; search: number; chats: FoundChat[] }
  | { kind: "done"; search: number; searched: number }
  | {
      /** Antigravity's titles were looked through, could not be listed, or it isn't installed. */
      kind: "antigravity";
      search: number;
      searched: number;
      state: "listed" | "failed" | "missing";
    };

/** `agy` prints local times with no zone, which the core passes on as if they were UTC. */
export function fromWallClock(asUtc: number): number {
  const at = new Date(asUtc);
  return new Date(
    at.getUTCFullYear(),
    at.getUTCMonth(),
    at.getUTCDate(),
    at.getUTCHours(),
    at.getUTCMinutes(),
  ).getTime();
}

/** Starts a search; batches of this search and any later one arrive on `onBatch`. */
export function startFind(
  query: string,
  onBatch: (batch: FindBatch) => void,
): Promise<number> {
  const results = new Channel<FindBatch>();
  results.onmessage = (batch) => {
    onBatch(
      batch.kind === "found"
        ? {
            ...batch,
            chats: batch.chats.map((chat) =>
              chat.cli === "agy"
                ? { ...chat, last: fromWallClock(chat.last) }
                : chat,
            ),
          }
        : batch,
    );
  };
  return invoke<number>("chat_find", { query, results });
}

/** The dialog closed, so the core stops searching and forgets what it read. */
export function closeFind(): Promise<void> {
  return invoke("chat_find_close");
}

/** Where a chat typed with `claude --resume <id>` is: open in another tab, or held by another account. */
export type Elsewhere =
  | { kind: "open"; tab: TabId }
  | {
      kind: "account";
      /** The tab it was typed in, which the move copies the chat to. */
      tab: TabId;
      id: string;
      from: AccountId;
      /** "That chat is on Main." */
      text: string;
      /** "Move it to Work" */
      moveLabel: string;
    };

/** The tab that has the chat now; its row may be older than that tab's move to another chat. */
export function tabWith(chat: FoundChat): Promise<TabId | null> {
  return invoke("chat_tab", { cli: chat.cli, session: chat.id });
}

/** Gives a saved, not yet started tab the found chat to resume. */
export function resumeFound(tab: TabId, session: string): Promise<void> {
  return invoke("chat_resume", { tab, session });
}

const GROUP_ORDER = { name: 0, text: 1, close: 2 } as const;

/** One chat of one program on one account. */
export function chatKey(chat: FoundChat): string {
  return `${chat.cli}/${String(chat.account)}/${chat.id}`;
}

/** Adds a batch to the list, one row per chat and account: name matches, then text, then close ones; better, then newest. */
export function merged(
  list: readonly FoundChat[],
  more: readonly FoundChat[],
): FoundChat[] {
  const seen = new Set(more.map(chatKey));
  return [...list.filter((c) => !seen.has(chatKey(c))), ...more].sort(
    (a, b) =>
      GROUP_ORDER[a.group] - GROUP_ORDER[b.group] ||
      b.score - a.score ||
      b.last - a.last,
  );
}

// Windows paths compare without case or slash direction, as Explorer does.
function normal(path: string): string {
  return path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

/** The project whose folder holds `folder`, the deepest one if several do, else a new one for it. */
export function projectFor(tree: Tree, folder: string): [Tree, ProjectId] {
  const wanted = normal(folder);
  const holding = tree.projects
    .filter((p) => {
      const own = normal(p.folder);
      return wanted === own || wanted.startsWith(`${own}/`);
    })
    .sort((a, b) => b.folder.length - a.folder.length)[0];
  return holding ? [tree, holding.id] : addProject(tree, folder);
}

/** "today 14:05", "yesterday", or a date, for a result's last message. */
export function whenText(
  last: number,
  now = Date.now(),
  locale?: string,
): string {
  const day = (t: number) => new Date(t).toDateString();
  if (day(last) === day(now)) {
    return new Date(last).toLocaleTimeString(locale, {
      hour: "numeric",
      minute: "2-digit",
    });
  }
  if (day(last) === day(now - 86_400_000)) return "yesterday";
  return new Date(last).toLocaleDateString(locale, {
    day: "numeric",
    month: "short",
    year:
      new Date(last).getFullYear() === new Date(now).getFullYear()
        ? undefined
        : "numeric",
  });
}
