import type { TabId } from "./tree";

export type LiveState =
  | { state: "working" }
  | { state: "idle" }
  /** A tool call, a question or a plan waits for the user's answer. */
  | { state: "asking" }
  | { state: "limited"; resetsAt: number | null };

type Life = LiveState | { state: "done" };

interface Entry {
  life: Life;
  /** The chat finished a turn while its tab was not shown, and the tab has not been opened since. */
  waiting: boolean;
}

export type Board = ReadonlyMap<TabId, Entry>;

export type Mark =
  | { kind: "working" }
  /** `asking` is a question or an approval; otherwise the turn is over. */
  | { kind: "waiting"; asking: boolean }
  | { kind: "limited"; resetsAt: number | null }
  | { kind: "done" };

/** A report about a tab: a live state, or its chat ending by itself. */
export type Change = LiveState | { state: "ended" };

export type Alert =
  | { kind: "finished" }
  | { kind: "asking" }
  | { kind: "limited"; resetsAt: number | null }
  | { kind: "ended" };

export interface View {
  shown: TabId | undefined;
  focused: boolean;
  alertsOn: boolean;
}

/** Alerts are off, or you are looking at the tab in a focused window. */
export function isQuiet(view: View, tab: TabId): boolean {
  return !view.alertsOn || (view.focused && view.shown === tab);
}

/** The end of a turn alerts, and each question before it, so a restored tab gives none. */
export function alertFor(
  board: Board,
  tab: TabId,
  change: Change,
  view: View,
): Alert | undefined {
  if (isQuiet(view, tab)) return undefined;
  const before = board.get(tab)?.life.state;
  // A question can come without the turn's start having been seen; a tab only just restored still says nothing.
  if (change.state === "asking") {
    return before === "working" || before === "idle"
      ? { kind: "asking" }
      : undefined;
  }
  if (before !== "working") return undefined;
  if (change.state === "idle") return { kind: "finished" };
  if (change.state === "limited") {
    return { kind: "limited", resetsAt: change.resetsAt };
  }
  return change.state === "ended" ? { kind: "ended" } : undefined;
}

export function reported(
  board: Board,
  tab: TabId,
  live: LiveState,
  shown: TabId | undefined,
): Board {
  const before = board.get(tab);
  const finished = before?.life.state === "working" && live.state !== "working";
  const waiting =
    live.state !== "working" &&
    tab !== shown &&
    (finished || (before?.waiting ?? false));
  return new Map(board).set(tab, { life: live, waiting });
}

export function exited(board: Board, tab: TabId): Board {
  return new Map(board).set(tab, { life: { state: "done" }, waiting: false });
}

/** Forgets a tab's state, as when its program is stopped to move the chat. */
export function cleared(board: Board, tab: TabId): Board {
  if (!board.has(tab)) return board;
  const next = new Map(board);
  next.delete(tab);
  return next;
}

export function opened(board: Board, tab: TabId): Board {
  const entry = board.get(tab);
  if (!entry?.waiting) return board;
  return new Map(board).set(tab, { ...entry, waiting: false });
}

/** Working shows over everything; a question waits until it is answered, looked at or not; idle shows nothing. */
export function markOf(board: Board, tab: TabId): Mark | undefined {
  const entry = board.get(tab);
  if (!entry) return undefined;
  const { life } = entry;
  if (life.state === "working" || life.state === "done") {
    return { kind: life.state };
  }
  if (life.state === "limited") {
    return { kind: "limited", resetsAt: life.resetsAt };
  }
  if (life.state === "asking") return { kind: "waiting", asking: true };
  return entry.waiting ? { kind: "waiting", asking: false } : undefined;
}

/** What a stopped chat waits for. */
export function waitingText(asking: boolean): string {
  return asking ? "Needs your answer" : "Finished its turn";
}

/** Ending the chat now would cut its turn short: it works, or waits for an answer to go on. */
export function isMidTurn(board: Board, tab: TabId): boolean {
  const state = board.get(tab)?.life.state;
  return state === "working" || state === "asking";
}

/** The next tab after `from`, in sidebar order and wrapping, whose chat is waiting on you. */
export function nextWaiting(
  board: Board,
  order: readonly TabId[],
  from: TabId | undefined,
): TabId | undefined {
  const at = from === undefined ? -1 : order.indexOf(from);
  const after = [...order.slice(at + 1), ...order.slice(0, at + 1)];
  return after.find(
    (id) => id !== from && markOf(board, id)?.kind === "waiting",
  );
}

/** Tabs whose program runs: each starts when first shown, so a restored tab never opened costs nothing. */
export function startedTabs(
  started: ReadonlySet<TabId>,
  shown: TabId | undefined,
  open: readonly TabId[],
): ReadonlySet<TabId> {
  const kept = [...started].filter((id) => open.includes(id));
  const adding = shown !== undefined && !started.has(shown);
  if (!adding && kept.length === started.size) return started;
  return new Set(adding ? [...kept, shown] : kept);
}

export function resetText(resetsAt: number, locale?: string): string {
  return new Date(resetsAt * 1000)
    .toLocaleTimeString(locale, { hour: "numeric", minute: "2-digit" })
    .replace(/\s+/g, " ")
    .toLowerCase();
}
