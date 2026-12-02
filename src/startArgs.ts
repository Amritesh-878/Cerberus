import { createSignal } from "solid-js";

import type { SpawnSpec } from "./pty";
import type { TabId } from "./tree";

interface Asked {
  run: number;
  args: readonly string[];
}

/** Arguments for one start of a tab, such as Antigravity CLI's `--continue`; any other start drops them. */
export function createStartArgs() {
  const [asked, setAsked] = createSignal<ReadonlyMap<TabId, Asked>>(new Map());
  return {
    /** The tab's spec for its start number `run`, with the arguments asked for that start. */
    specFor: (id: TabId, spec: SpawnSpec, run: number): SpawnSpec => {
      const entry = asked().get(id);
      return entry?.run === run && entry.args.length > 0
        ? { ...spec, args: [...spec.args, ...entry.args] }
        : spec;
    },
    ask: (id: TabId, run: number, args: readonly string[]) => {
      setAsked((all) => new Map(all).set(id, { run, args }));
    },
    /** Every change of a tab's start number; one the arguments were not asked for forgets them. */
    ran: (id: TabId, run: number) => {
      setAsked((all) => {
        const entry = all.get(id);
        if (!entry || entry.run === run) return all;
        const next = new Map(all);
        next.delete(id);
        return next;
      });
    },
  };
}
