import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createSignal, onCleanup } from "solid-js";
import { createStore, reconcile } from "solid-js/store";

import type { AccountId, Profiles } from "./accounts";
import { resetText } from "./board";
import type { TabId } from "./tree";

export interface LiveWindow {
  /** 0 to 100. */
  used: number;
  /** Unix seconds. */
  resetsAt: number;
  /** Past its reset when the core last looked. */
  reset?: boolean;
  /** Kept from before this start: when it was reported, in Unix milliseconds. */
  asOf?: number | null;
}

/** "in 2h 10m", "in 45m", "in 3d 4h": how long until a window resets. */
export function untilText(resetsAt: number, nowS: number): string {
  const minutes = Math.max(0, Math.ceil((resetsAt - nowS) / 60));
  if (minutes < 1) return "in under a minute";
  if (minutes < 60) return `in ${String(minutes)}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `in ${String(hours)}h ${String(minutes % 60)}m`;
  return `in ${String(Math.floor(hours / 24))}d ${String(hours % 24)}h`;
}

/** How full a window's bar shows: the account's own colour, amber from the warning line, red when spent. */
export function meterLevel(
  used: number,
  warnAt: number,
): "ok" | "warn" | "full" {
  if (used >= 100) return "full";
  return used >= warnAt ? "warn" : "ok";
}

export interface TabLive {
  tab: TabId;
  /** `null` in an Antigravity tab. */
  account: AccountId | null;
  /** A Claude chat's own name, for the tab's; never saved, since it is chat text. */
  chatName: string | null;
  /** 0 to 100; `null` until the chat's first reply. */
  context: number | null;
  /** Tokens in the context window; `null` until the chat's first reply. */
  contextTokens: number | null;
  /** Unix seconds when the prompt cache expires; `null` while Claude Code hasn't said. */
  cacheExpiresAt: number | null;
  model: string | null;
  /** The user's own status line runs where Cerberus can't wrap it, so this tab reports no context. */
  keptTheirs: boolean;
  /** An Antigravity tab whose `agy` runs without Cerberus's hooks, so nothing tells its files. */
  untold: boolean;
  /** Files the chat wrote, newest first. */
  outputs: Output[];
  /** Background shells and subagents still running, oldest first. */
  tasks: RunningTask[];
  /** The last finished ones, newest first. */
  done: RunningTask[];
  finished: number;
}

export interface Output {
  name: string;
  /** Relative to the tab's folder when inside it; empty for the folder itself. */
  folder: string;
  path: string;
  /** Milliseconds since the epoch. */
  at: number;
}

export interface RunningTask {
  id: string;
  /** `unnamed` while Antigravity only counts it, or when it ended without a summary. */
  kind: "shell" | "subagent" | "unnamed";
  /** `shell`, or the subagent's type. */
  label: string;
  /** The chat's short summary of it, or the name of an Antigravity subagent; never the command. */
  description: string | null;
  /** Milliseconds since the epoch when Cerberus first saw it. */
  since: number;
  /** When it finished, in the same clock; null while it runs. */
  ended: number | null;
  /** Its exit code, which only Antigravity gives. */
  exit: number | null;
}

/** "45s", "3m 12s", "1h 04m": how long a task has run. */
export function elapsedText(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  if (seconds < 60) return `${String(seconds)}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60)
    return `${String(minutes)}m ${String(seconds % 60).padStart(2, "0")}s`;
  return `${String(Math.floor(minutes / 60))}h ${String(minutes % 60).padStart(2, "0")}m`;
}

/** Opens a file the tab's chat wrote; the core refuses any other path. */
export function openOutput(tab: TabId, path: string): Promise<void> {
  return invoke("live_open_output", { tab, path });
}

/** A file the chat wrote as the core read it for the file pane. */
export type FileView =
  /** `base` is the `HEAD` version; `null` outside a repo or for an untracked file. */
  | { kind: "text"; text: string; base: string | null }
  | { kind: "tooBig"; size: number }
  | { kind: "binary" }
  | { kind: "gone" }
  /** Claude Code's login token or prompt history, which the app never reads. */
  | { kind: "private" };

/** Reads a file the tab's chat wrote, with its `HEAD` version; the core refuses any other path. */
export function readOutput(tab: TabId, path: string): Promise<FileView> {
  return invoke("live_read_output", { tab, path });
}

/** Changes whenever the file does; `null` when it is gone or not the chat's. */
export function outputStamp(tab: TabId, path: string): Promise<string | null> {
  return invoke("live_output_stamp", { tab, path });
}

export interface Meter {
  account: AccountId;
  fiveHour: LiveWindow | null;
  sevenDay: LiveWindow | null;
  /** Replied several times since the app started with no usage numbers: its plan doesn't report them. */
  silent?: boolean;
}

export interface LiveWarning {
  account: AccountId;
  tab: TabId;
  used: number;
  resetsAt: number;
  /** When the reading came, in Unix milliseconds. */
  asOf: number;
  /** Other accounts not known to be past the line. */
  offers: AccountId[];
}

/** One account's share of a window's bar. */
export interface Segment {
  account: AccountId;
  /** 0 to 100; `null` when there is no reading for the window now running. */
  used: number | null;
  /** Unix seconds. */
  resetsAt: number | null;
  /** A reading kept from before this start: when it came, in Unix milliseconds. */
  asOf: number | null;
  /** When the last reading came, in Unix milliseconds, whether or not its window still runs. */
  lastReading: number | null;
  silent: boolean;
}

/** Every account's use of each window, in the accounts' order, read or not. */
export interface Pool {
  fiveHour: Segment[];
  sevenDay: Segment[];
}

export interface LiveView {
  tabs: TabLive[];
  /** Only accounts that reported; any other is unknown. */
  meters: Meter[];
  pool: Pool;
  warnings: LiveWarning[];
  /** Antigravity's own two windows, one segment each, read or not. */
  agy: Pool;
  agyWarning: LiveWarning | null;
}

export const EMPTY_VIEW: LiveView = {
  tabs: [],
  meters: [],
  pool: { fiveHour: [], sevenDay: [] },
  warnings: [],
  agy: { fiveHour: [], sevenDay: [] },
  agyWarning: null,
};

/** A reset's clock time, with its weekday when it is a day or more away. */
export function resetWhen(
  resetsAt: number,
  nowS: number,
  locale?: string,
): string {
  const time = resetText(resetsAt, locale);
  if (resetsAt - nowS < 86_400) return time;
  const day = new Date(resetsAt * 1000).toLocaleDateString(locale, {
    weekday: "short",
  });
  return `${day} ${time}`;
}

/** Readings come only with a reply in a Cerberus tab, so one older than this may miss use elsewhere and dims. */
export const STALE_AFTER_MS = 15 * 60_000;

/** A reading's time of day, "12:44 pm", from Unix milliseconds. */
export function readingTime(ms: number, locale?: string): string {
  return resetText(Math.floor(ms / 1000), locale);
}

/** When the segment's reading came, in Unix milliseconds; `null` with none. */
export function readingAt(segment: Segment): number | null {
  return segment.asOf ?? segment.lastReading;
}

/** Whether a segment's reading is older than `STALE_AFTER_MS`, so it dims. */
export function staleReading(segment: Segment, nowS: number): boolean {
  const at = readingAt(segment);
  return at !== null && nowS * 1000 - at > STALE_AFTER_MS;
}

/** The segment's use while its window still runs at `nowS`, else `null`: a reading past its reset is no reading. */
export function currentUse(segment: Segment, nowS: number): number | null {
  if (segment.used === null || segment.resetsAt === null) return null;
  return segment.resetsAt > nowS ? segment.used : null;
}

/** What hovering or tapping a segment says: the account, its use and its reset, or why there is none. */
export function segmentText(
  name: string,
  segment: Segment,
  nowS: number,
): string {
  if (segment.silent) return `${name}: this plan doesn't report usage`;
  const used = currentUse(segment, nowS);
  if (used === null || segment.resetsAt === null) {
    return segment.lastReading === null
      ? `${name}: no reading yet`
      : `${name}: no reading since ${readingTime(segment.lastReading)}`;
  }
  const at = readingAt(segment);
  const when = at === null ? "" : ` · as of ${readingTime(at)}`;
  return `${name}: ${percentText(used)} · resets ${resetWhen(segment.resetsAt, nowS)}, ${untilText(segment.resetsAt, nowS)}${when}`;
}

/** Whole percent, as the cards and the warning show it. */
export function percentText(used: number): string {
  return `${String(Math.round(used))}%`;
}

/** "work is at 87%, resets 6:40pm". */
export function warningText(
  account: string,
  warning: Pick<LiveWarning, "used" | "resetsAt">,
  locale?: string,
): string {
  return `${account} is at ${percentText(warning.used)}, resets ${resetText(warning.resetsAt, locale)}`;
}

// A copy, as the store keeps what it is given, with an `id` for each row it can match with its last one.
function withIds(view: LiveView): LiveView {
  const copy = structuredClone(view);
  return {
    ...copy,
    tabs: copy.tabs.map((tab) => ({
      ...tab,
      id: tab.tab,
      outputs: tab.outputs.map((output) => ({ ...output, id: output.path })),
    })),
  };
}

/** The core's latest view, kept current from its `live` events. */
export function createLiveFeed(
  onWarning: (warning: LiveWarning) => void,
  onAgyWarning: (warning: LiveWarning) => void,
) {
  const [view, setLatest] = createSignal<LiveView>(EMPTY_VIEW);
  const [rows, setRows] = createStore<LiveView>(withIds(EMPTY_VIEW));
  const setView = (next: LiveView) => {
    setLatest(next);
    setRows(reconcile(withIds(next), { key: "id" }));
  };
  let heard = false;
  const changes = listen<LiveView>("live", (event) => {
    heard = true;
    setView(event.payload);
  });
  const warnings = listen<LiveWarning>("live-warning", (event) => {
    onWarning(event.payload);
  });
  const agyWarnings = listen<LiveWarning>("live-agy-warning", (event) => {
    onAgyWarning(event.payload);
  });
  // Asked once the page listens, since the core never sends the same view twice.
  changes
    .then(() => invoke<LiveView>("live_view"))
    .then(
      (first) => {
        // An event that came first is newer than this answer.
        if (!heard) setView(first);
      },
      (error: unknown) => {
        console.error("could not read the live cards:", error);
      },
    );
  onCleanup(() => {
    void changes.then((stop) => {
      stop();
    });
    void warnings.then((stop) => {
      stop();
    });
    void agyWarnings.then((stop) => {
      stop();
    });
  });
  return {
    /** A new object with each change, for what has to act on one. */
    view,
    /** The same view for drawing: a row that stays keeps its element, and with it a hover or the focus. */
    rows,
  };
}

export function dismissWarning(account: AccountId): Promise<void> {
  return invoke("live_dismiss", { account });
}

let liveSaving: Promise<unknown> = Promise.resolve();

export function setLive(on: boolean): Promise<Profiles> {
  const saved = liveSaving.then(() => invoke<Profiles>("set_live", { on }));
  liveSaving = saved.catch(() => undefined);
  return saved;
}

export function setWarnAt(percent: number): Promise<Profiles> {
  const saved = liveSaving.then(() =>
    invoke<Profiles>("set_warn_at", { percent }),
  );
  liveSaving = saved.catch(() => undefined);
  return saved;
}
