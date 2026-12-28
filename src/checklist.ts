import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { onCleanup, onMount, untrack } from "solid-js";
import { createStore, reconcile } from "solid-js/store";

import type { TabId } from "./tree";

export interface CheckItem {
  /** Stays the item's own, whatever happens to the others. */
  id: number;
  text: string;
  done: boolean;
}

/** One change about the items it names, never the whole list, so nothing Claude does meanwhile is lost. */
export type CheckChange =
  | { kind: "add"; text: string }
  | { kind: "tick"; id: number; done: boolean }
  | { kind: "edit"; id: number; text: string }
  /** In front of `before`, or to the end with `null`. */
  | { kind: "move"; id: number; before: number | null }
  | { kind: "remove"; id: number }
  /** The items seen ticked. */
  | { kind: "clear"; ids: number[] };

/** The list a tab shows. */
interface ShownList {
  /** Another number once the tab shows another chat's list. */
  list: number;
  items: CheckItem[];
}

interface ChecklistsView {
  lists: Record<TabId, ShownList>;
  /** An old file was set aside. */
  notice: string | null;
  /** Why checklists are off this run. */
  off: string | null;
}

/** The core answers once the change is saved, and refuses one for a `list` the tab no longer shows; the list itself comes with its event. */
export function changeChecklist(
  tab: TabId,
  list: number,
  change: CheckChange,
): Promise<void> {
  return invoke("checklist_change", { tab, list, change });
}

/** What the panel's row says at its end: "3 of 7". */
export function checkCount(items: readonly CheckItem[]): string {
  if (items.length === 0) return "Empty";
  const done = items.filter((item) => item.done).length;
  return `${String(done)} of ${String(items.length)}`;
}

/** Where one step up or down puts an item: in front of which one, `null` for the end, or nothing at either end. */
export function checkNudge(
  items: readonly CheckItem[],
  id: number,
  step: 1 | -1,
): number | null | undefined {
  const at = items.findIndex((item) => item.id === id);
  if (at === -1) return undefined;
  if (step === -1) return items[at - 1]?.id;
  if (at + 1 >= items.length) return undefined;
  return items[at + 2]?.id ?? null;
}

/** The checklist of each tab's chat, kept current from the core's `checklist` event. */
export function createChecklists() {
  const [view, setView] = createStore<ChecklistsView>({
    lists: {},
    notice: null,
    off: null,
  });
  const put = (tab: TabId, { list, items }: ShownList) => {
    if (untrack(() => view.lists[tab]?.list) === list)
      // By id, so a row and what is typed in it stay when another item changes.
      setView("lists", tab, "items", reconcile(items, { key: "id" }));
    else setView("lists", tab, { list, items });
  };
  onMount(() => {
    // An event that lands first is newer than the view asked for, so it wins.
    const heard = new Set<TabId>();
    const listening = listen<ShownList & { tab: TabId }>(
      "checklist",
      ({ payload }) => {
        heard.add(payload.tab);
        put(payload.tab, payload);
      },
    );
    void listening.then(() =>
      invoke<ChecklistsView | null>("checklists_view").then(
        (first) => {
          if (!first) return;
          setView({ notice: first.notice, off: first.off });
          for (const [key, shown] of Object.entries(first.lists)) {
            if (!heard.has(Number(key))) put(Number(key), shown);
          }
        },
        (error: unknown) => {
          console.error("checklists unavailable:", error);
        },
      ),
    );
    onCleanup(() => {
      void listening.then((stop) => {
        stop();
      });
    });
  });
  return {
    items: (tab: TabId): readonly CheckItem[] => view.lists[tab]?.items ?? [],
    /** Which list that is, for a change to name; 0 is a new tab's first. */
    list: (tab: TabId): number => view.lists[tab]?.list ?? 0,
    notice: () => view.notice,
    off: () => view.off,
  };
}

export type Checklists = ReturnType<typeof createChecklists>;
