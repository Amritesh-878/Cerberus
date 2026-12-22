import type { AccountId } from "./accounts";
import { resetText } from "./board";
import {
  currentUse,
  meterLevel,
  type Pool,
  percentText,
  readingAt,
  readingTime,
  resetWhen,
  type Segment,
  staleReading,
  untilText,
} from "./live";

/** One window's use in an account's row: its percent and colour, or `null` with no reading. */
export interface UseCell {
  text: string;
  level: "ok" | "warn" | "full";
}

/** What an account's row under the bars shows. */
export type UsageRow =
  | { kind: "silent" }
  | { kind: "unread"; text: string }
  | {
      kind: "read";
      fiveHour: UseCell | null;
      weekly: UseCell | null;
      /** The 5-hour reset's time, never the weekly one, which a 240 px row has no room for; empty with no 5-hour reading. */
      resets: string;
      /** When the newest reading shown came, as "9:54 pm"; `null` if the core gave no time. */
      readAt: string | null;
      /** The reading is older than 15 minutes, so the row dims. */
      stale: boolean;
    };

function cell(
  segment: Segment | undefined,
  nowS: number,
  warnAt: number,
): UseCell | null {
  const used = segment ? currentUse(segment, nowS) : null;
  return used === null
    ? null
    : { text: percentText(used), level: meterLevel(used, warnAt) };
}

/** The weekly reset in a row's title, with its date so it is never read as a time today: "Dec 21, 5:30 am". */
export function weekReset(resetsAt: number, locale?: string): string {
  const date = new Date(resetsAt * 1000).toLocaleDateString(locale, {
    month: "short",
    day: "numeric",
  });
  return `${date}, ${resetText(resetsAt, locale)}`;
}

// One status line carries both windows, so the newer time is the row's.
function newestRead(first: Segment, rest: readonly Segment[]): Segment {
  return rest.reduce(
    (a, b) => ((readingAt(b) ?? 0) > (readingAt(a) ?? 0) ? b : a),
    first,
  );
}

/** A 5-hour window that has reset starts again with the account's next reply; short, so the row fits a 240 px panel. */
export const FIVE_HOUR_EMPTY = "reset";

/** An account's row from its two segments: both percents and the sooner reset, or why there is none. */
export function usageRow(
  fiveHour: Segment | undefined,
  weekly: Segment | undefined,
  nowS: number,
  warnAt: number,
): UsageRow {
  const both = [fiveHour, weekly].filter((s) => s !== undefined);
  if (both.some((s) => s.silent)) return { kind: "silent" };
  const [first, ...rest] = both.filter((s) => currentUse(s, nowS) !== null);
  if (first === undefined) {
    const last = Math.max(0, ...both.map((s) => s.lastReading ?? 0));
    return {
      kind: "unread",
      text:
        last === 0 ? "no reading yet" : `no reading since ${readingTime(last)}`,
    };
  }
  const fiveReset =
    fiveHour && currentUse(fiveHour, nowS) !== null ? fiveHour.resetsAt : null;
  const newest = newestRead(first, rest);
  const at = readingAt(newest);
  return {
    kind: "read",
    fiveHour: cell(fiveHour, nowS, warnAt),
    weekly: cell(weekly, nowS, warnAt),
    resets: fiveReset === null ? "" : resetText(fiveReset),
    readAt: at === null ? null : readingTime(at),
    stale: staleReading(newest, nowS),
  };
}

/** One window's line in a row's title: "5-hour: 24% · resets 6:40 pm, in 2h 10m". */
function windowLine(
  label: string,
  segment: Segment | undefined,
  nowS: number,
): string {
  const used = segment ? currentUse(segment, nowS) : null;
  if (!segment || used === null || segment.resetsAt === null) {
    return `${label}: no reading`;
  }
  const when =
    label === "Weekly"
      ? weekReset(segment.resetsAt)
      : resetWhen(segment.resetsAt, nowS);
  return `${label}: ${percentText(used)} · resets ${when}, ${untilText(segment.resetsAt, nowS)}`;
}

/** The row's hover text: the account, then each window's use and reset in full. */
export function usageRowTitle(
  name: string,
  fiveHour: Segment | undefined,
  weekly: Segment | undefined,
  nowS: number,
): string {
  const row = usageRow(fiveHour, weekly, nowS, 100);
  if (row.kind === "silent") return `${name}: this plan doesn't report usage`;
  if (row.kind === "unread") return `${name}: ${row.text}`;
  const lines = [
    name,
    windowLine("5-hour", fiveHour, nowS),
    windowLine("Weekly", weekly, nowS),
  ];
  if (row.readAt === null) return lines.join("\n");
  const when = row.stale ? `last reading ${row.readAt}` : `as of ${row.readAt}`;
  return [...lines, when].join("\n");
}

/** Each window's segment for an account, found by id. */
export function segmentsOf(
  pool: Pool,
  account: AccountId,
): { fiveHour: Segment | undefined; weekly: Segment | undefined } {
  return {
    fiveHour: pool.fiveHour.find((s) => s.account === account),
    weekly: pool.sevenDay.find((s) => s.account === account),
  };
}

/** "12:31 pm" for one time, else "12:31 pm to 12:44 pm", earliest first. */
function timesText(times: ReadonlyMap<string, number>): string {
  const sorted = [...times].sort((a, b) => a[1] - b[1]).map(([text]) => text);
  const first = sorted[0] ?? "";
  const last = sorted.at(-1) ?? first;
  return first === last ? first : `${first} to ${last}`;
}

/** The line under the rows: when the readings came, and for dimmed rows how old they are. */
export function readingsNote(
  accounts: readonly { id: AccountId }[],
  pool: Pool,
  nowS: number,
): string | undefined {
  // Each time's text with its order, so a range reads earliest first.
  const fresh = new Map<string, number>();
  const stale = new Map<string, number>();
  for (const account of accounts) {
    const { fiveHour, weekly } = segmentsOf(pool, account.id);
    const row = usageRow(fiveHour, weekly, nowS, 100);
    if (row.kind !== "read" || row.readAt === null) continue;
    const read = [fiveHour, weekly].filter(
      (s): s is Segment => s !== undefined && currentUse(s, nowS) !== null,
    );
    const at = Math.max(...read.map((s) => readingAt(s) ?? 0));
    (row.stale ? stale : fresh).set(row.readAt, at);
  }
  const dimmed =
    stale.size === 0
      ? undefined
      : stale.size === 1
        ? `last reading ${timesText(stale)}`
        : "over 15 min old";
  if (fresh.size === 0) return dimmed && `Dimmed rows: ${dimmed}`;
  const now = `As of ${timesText(fresh)}`;
  return dimmed === undefined ? now : `${now} · dimmed: ${dimmed}`;
}
