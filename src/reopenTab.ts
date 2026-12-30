import { invoke } from "@tauri-apps/api/core";
import { batch, createSignal } from "solid-js";

import { isRemoved } from "./accounts";
import type { AppSetup } from "./appSetup";
import { withClosed } from "./closedTabs";
import { startedByHand } from "./handChat";
import { installed } from "./tab";
import type { Tabs } from "./tabsState";
import type { TabId } from "./tree";

/** What the core did: the chat is in the new tab, or another tab has it. */
type Reopened =
  | {
      kind: "here";
      ended: boolean;
      /** Its chat was typed in its shell just before it closed, so the page has it as that shell. */
      typed: { cli: "claude" | "agy"; cwd: string | null } | null;
    }
  | { kind: "openIn"; tab: TabId };

/** Brings closed tabs back, the last one first. */
export function createReopen(
  setup: AppSetup,
  tabs: Tabs,
  /** Hears of a closed tab that is `tab` now, once the core gave it its chat. */
  cameBack: (closed: TabId, tab: TabId) => void,
) {
  const { tree, setTree, closedTabs } = tabs;
  const [failed, setFailed] = createSignal<string>();

  /** Undoes a tab that could not come back; it was never the user's to close. */
  const undo = (id: TabId, before: TabId | undefined) => {
    const here = tabs.active() === id;
    tabs.discard(id);
    if (here && before !== undefined && tabs.tabById(before))
      tabs.select(before);
  };

  const bringLast = async (): Promise<void> => {
    const profiles = setup.profiles();
    const programs = setup.programsFailed() ? [] : setup.programList();
    if (!profiles || !programs) return;
    const closed = closedTabs.take();
    if (!closed) return;
    const old = closed.tab.id;
    let id: TabId | undefined;
    const before = tabs.active();
    try {
      // The core has the closed tab's chat only once the save the close queued is in.
      await tabs.saved();
      const other = await invoke<TabId | null>("closed_tab_open_in", {
        closed: old,
      });
      if (other !== null && tabs.tabById(other)) {
        closedTabs.renamed(old, other);
        tabs.select(other);
        return;
      }
      const made = withClosed(tree(), closed, profiles, programs);
      if (!made) return;
      const [next, added] = made;
      const launch = next.tabs.find((t) => t.id === added)?.launch;
      if (launch?.account && isRemoved(profiles, launch.account.id)) {
        setFailed(`"${closed.tab.title}" was on an account that is gone.`);
        return;
      }
      if (!setup.programsFailed() && !installed(programs, closed.tab.program)) {
        setFailed(
          `"${closed.tab.title}" ran ${closed.label}, which is not installed.`,
        );
        return;
      }
      id = added;
      batch(() => {
        // Held until the core has given it its chat, or it would start a new one.
        tabs.holdBack(added);
        setTree(next);
        tabs.select(added);
      });
      closedTabs.renamed(old, added);
      await tabs.saved();
      const done = await invoke<Reopened>("tab_bring_back", {
        closed: old,
        tab: added,
      });
      if (done.kind === "openIn") {
        undo(added, before);
        if (tabs.tabById(done.tab)) {
          closedTabs.renamed(added, done.tab);
          tabs.select(done.tab);
        }
        return;
      }
      if (!tabs.tabById(added)) return;
      batch(() => {
        if (done.typed) {
          const { cli, cwd } = done.typed;
          const choice = installed(programs, cli);
          setTree(startedByHand(tree(), added, cli, choice, cwd));
        }
        tabs.markEnded(added, done.ended);
        tabs.letStart(added);
      });
      cameBack(old, added);
    } catch (error) {
      if (id !== undefined) {
        undo(id, before);
        closedTabs.renamed(id, old);
      }
      // Its project went meanwhile, and its closed tabs with it.
      if (!tree().projects.some((p) => p.id === closed.tab.projectId)) return;
      closedTabs.putBack(closed, id);
      setFailed(`"${closed.tab.title}" could not come back: ${String(error)}.`);
    } finally {
      closedTabs.done(old);
      tabs.tellClosed();
    }
  };

  // One at a time, as a tab can belong under the one that comes back before it.
  let last: Promise<void> = Promise.resolve();
  return {
    reopen: () => {
      last = last.then(bringLast);
    },
    /** Why the last one didn't come back. */
    failed,
    setFailed,
  };
}
