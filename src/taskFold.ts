import { createSignal } from "solid-js";

import type { RunningTask } from "./live";
import type { TabId } from "./tree";

/** Where Clear finished was pressed: the finished tasks it hid, by id, and how many had finished by then. */
export interface Cleared {
  // Ids, not finish times, so a clock moved back cannot hide a task that finishes later.
  ids: ReadonlySet<string>;
  count: number;
}

/** The finished tasks still shown, newest first, and how many finished since the last clear. */
export function shownFinished(
  done: readonly RunningTask[],
  finished: number,
  cleared: Cleared | undefined,
): { rows: RunningTask[]; count: number } {
  // A restarted chat counts from zero again, so an older clear no longer applies.
  const point = cleared && cleared.count <= finished ? cleared : undefined;
  if (!point) return { rows: [...done], count: finished };
  return {
    rows: done.filter((t) => !point.ids.has(t.id)),
    count: finished - point.count,
  };
}

/** The point a clear now sets: every task finished so far is hidden, and later ones still show. */
export function clearPoint(
  done: readonly RunningTask[],
  finished: number,
): Cleared {
  return { ids: new Set(done.map((t) => t.id)), count: finished };
}

// Cerberus's view only, kept in memory for this run: Claude Code's files are never changed.
const [cleared, setCleared] = createSignal<ReadonlyMap<TabId, Cleared>>(
  new Map(),
);

export function clearedOf(tab: TabId | undefined): Cleared | undefined {
  return tab === undefined ? undefined : cleared().get(tab);
}

/** Drops what is kept for a closed tab. */
export function forgetCleared(tab: TabId): void {
  if (!cleared().has(tab)) return;
  setCleared((all) => {
    const next = new Map(all);
    next.delete(tab);
    return next;
  });
}

export function clearFinished(tab: TabId, point: Cleared): void {
  setCleared((all) => new Map(all).set(tab, point));
}
