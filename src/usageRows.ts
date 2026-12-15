import type { AccountId } from "./accounts";
import { resetText } from "./board";
import {
  currentUse,
  meterLevel,
  type Pool,
  percentText,
  resetWhen,
  type Segment,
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
      /** When a reading kept from before a restart came, as "9:54 pm". */
      keptAt: string | null;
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

function clockOf(ms: number): string {
  return resetText(Math.floor(ms / 1000));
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
  const read = both.filter((s) => currentUse(s, nowS) !== null);
  if (read.length === 0) {
    const last = Math.max(0, ...both.map((s) => s.lastReading ?? 0));
    return {
      kind: "unread",
      text: last === 0 ? "no reading yet" : `no reading since ${clockOf(last)}`,
    };
  }
  const fiveReset =
    fiveHour && currentUse(fiveHour, nowS) !== null ? fiveHour.resetsAt : null;
  const kept = read.find((s) => s.asOf !== null)?.asOf ?? null;
  return {
    kind: "read",
    fiveHour: cell(fiveHour, nowS, warnAt),
    weekly: cell(weekly, nowS, warnAt),
    resets: fiveReset === null ? "" : resetText(fiveReset),
    keptAt: kept === null ? null : clockOf(kept),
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
  return row.keptAt === null
    ? lines.join("\n")
    : [...lines, `as of ${row.keptAt}`].join("\n");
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

/** The line under the rows while any shows a reading from before a restart: its time when they share one. */
export function keptNote(
  accounts: readonly { id: AccountId }[],
  pool: Pool,
  nowS: number,
): string | undefined {
  const times = new Set<string>();
  for (const account of accounts) {
    const { fiveHour, weekly } = segmentsOf(pool, account.id);
    const row = usageRow(fiveHour, weekly, nowS, 100);
    if (row.kind === "read" && row.keptAt !== null) times.add(row.keptAt);
  }
  if (times.size === 0) return undefined;
  const [only] = times;
  return times.size === 1 && only !== undefined
    ? `Dimmed rows: last reading ${only}`
    : "Dimmed rows: from before a restart";
}
