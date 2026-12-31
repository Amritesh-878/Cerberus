import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { batch, createSignal, onCleanup, onMount, untrack } from "solid-js";
import { createStore, reconcile } from "solid-js/store";

import { createNotesEditor, type NotesEditor } from "./notesEditor";
import type { TabId } from "./tree";

export interface CheckItem {
  /** Stays the item's own, whatever happens to the others. */
  id: number;
  text: string;
  done: boolean;
  label?: string;
}

/** Which items the list shows: all, the open ones or the ticked ones. */
export type CheckShow = "all" | "todo" | "done";

/** One change about the items it names, never the whole list, so nothing Claude does meanwhile is lost. */
export type CheckChange =
  | { kind: "add"; text: string; label?: string }
  | { kind: "tick"; id: number; done: boolean }
  /** What is left out stays as it is; an empty label takes it off. */
  | { kind: "edit"; id: number; text?: string; label?: string }
  /** In front of `before`, or to the end with `null`. */
  | { kind: "move"; id: number; before: number | null }
  | { kind: "remove"; id: number }
  /** The items seen ticked. */
  | { kind: "clear"; ids: number[] };

export interface Notes {
  text: string;
  /** Names this exact text, for a change to say what it was made on. */
  version: string;
}

const NO_NOTES: Notes = { text: "", version: "" };

/** What a tab's chat has: its checklist and its notes. */
interface ShownList {
  /** Another number once the tab shows another chat's. */
  list: number;
  items: CheckItem[];
  notes?: Notes;
  /** The chat doesn't get the notes by itself, so the user types them in. */
  byHand?: boolean;
  /** Which of the two the chat itself just changed. */
  byChat?: ChatCard | null;
}

/** The cards that the chat can change too. */
export type ChatCard = "checklist" | "notes";

/** What is typed in one tab's checklist. It outlives the card, so a change under way ends in the fields it came from. */
function createCheckDraft() {
  const [adding, setAdding] = createSignal("");
  const [editing, setEditing] = createSignal<{
    item: CheckItem;
    was: string;
    wasLabel: string;
  }>();
  const [draft, setDraft] = createSignal("");
  const [labelDraft, setLabelDraft] = createSignal("");
  const [error, setError] = createSignal<string>();
  return {
    /** The list that `editing` is about. */
    list: 0,
    /** An add or an edit is on its way to the core. */
    saving: false,
    adding,
    setAdding,
    editing,
    setEditing,
    draft,
    setDraft,
    labelDraft,
    setLabelDraft,
    error,
    setError,
  };
}

export type CheckDraft = ReturnType<typeof createCheckDraft>;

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

/** What the card says at its end: "3 of 7". */
export function checkCount(items: readonly CheckItem[]): string {
  const done = items.filter((item) => item.done).length;
  return `${String(done)} of ${String(items.length)}`;
}

/** Whether an item is shown under these choices. */
export function checkShown(
  item: CheckItem,
  show: CheckShow,
  label: string | undefined,
): boolean {
  if (label !== undefined && item.label !== label) return false;
  return show === "all" || item.done === (show === "done");
}

/** The labels in use, each once, in the order of the items. */
export function checkLabels(items: readonly CheckItem[]): string[] {
  return [...new Set(items.flatMap((item) => item.label ?? []))];
}

/** Why a list with items shows none: "Nothing left to do. 3 done." */
export function nothingShown(
  items: readonly CheckItem[],
  show: CheckShow,
  label: string | undefined,
): string {
  const other = show === "todo" ? "done" : "todo";
  const count = String(
    items.filter((item) => checkShown(item, other, label)).length,
  );
  const which = label === undefined ? "" : ` in “${label}”`;
  return show === "todo"
    ? `Nothing left to do${which}. ${count} done.`
    : `Nothing done${which} yet. ${count} to do.`;
}

/** In front of which item one goes to end up right after `after`, whatever else the list holds; `null` for the end. */
export function checkAfter(
  items: readonly CheckItem[],
  id: number,
  after: number | undefined,
): number | null {
  const rest = items.filter((item) => item.id !== id);
  const at = rest.findIndex((item) => item.id === after);
  return at === -1 ? null : (rest[at + 1]?.id ?? null);
}

/** The checklist and the notes of each tab's chat, kept current from the core's `checklist` event. */
export function createChecklists() {
  const [view, setView] = createStore<ChecklistsView>({
    lists: {},
    notice: null,
    off: null,
  });
  // For every list, until Cerberus closes.
  const [show, setShow] = createSignal<CheckShow>("all");
  // Each tab's chosen label, for the list it was chosen in.
  const [labels, setLabels] = createSignal<
    ReadonlyMap<TabId, { list: number; label: string }>
  >(new Map());
  const setLabel = (tab: TabId, label: string | undefined) => {
    setLabels((all) => {
      const next = new Map(all);
      if (label === undefined) next.delete(tab);
      else next.set(tab, { list: view.lists[tab]?.list ?? 0, label });
      return next;
    });
  };
  // What each tab's chat changed since the user last had that card on screen, as `tab card`.
  const [news, updateNews] = createSignal<ReadonlySet<string>>(new Set());
  const setNews = (tab: TabId, card: ChatCard, on: boolean) => {
    updateNews((all) => {
      const next = new Set(all);
      const key = `${String(tab)} ${card}`;
      if (on) next.add(key);
      else next.delete(key);
      return next;
    });
  };
  const forgetNews = (tab: TabId) => {
    setNews(tab, "checklist", false);
    setNews(tab, "notes", false);
  };
  const put = (tab: TabId, shown: ShownList) => {
    const { list, items, notes = NO_NOTES, byHand = false } = shown;
    // What the chat before had changed is no news about this one.
    if (untrack(() => view.lists[tab]?.list ?? 0) !== list) forgetNews(tab);
    if (shown.byChat) setNews(tab, shown.byChat, true);
    const chosen = untrack(labels).get(tab);
    // Dropped for good, so it doesn't hide items again when the label comes back.
    if (
      chosen &&
      (chosen.list !== list || !checkLabels(items).includes(chosen.label))
    )
      setLabel(tab, undefined);
    if (untrack(() => view.lists[tab]?.list) === list)
      batch(() => {
        // By id, so a row and what is typed in it stay when another item changes.
        setView("lists", tab, "items", reconcile(items, { key: "id" }));
        setView("lists", tab, "notes", notes);
        setView("lists", tab, "byHand", byHand);
      });
    else setView("lists", tab, { list, items, notes, byHand });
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
  const checkDrafts = new Map<TabId, CheckDraft>();
  const notesEditors = new Map<TabId, NotesEditor>();
  /** Those that a tab closed with words not saved, for when it is reopened. */
  const closedEditors = new Map<TabId, NotesEditor>();
  const notesSaves = new Set<Promise<void>>();
  /** Once every save of notes under way has ended, well or not. */
  const notesSaved = async (): Promise<void> => {
    await Promise.all(notesSaves);
  };
  const notes = (tab: TabId): Notes => view.lists[tab]?.notes ?? NO_NOTES;
  const list = (tab: TabId): number => view.lists[tab]?.list ?? 0;
  const notesEditor = (tab: TabId): NotesEditor => {
    const editor =
      notesEditors.get(tab) ??
      createNotesEditor(
        tab,
        // Read out here, since the store changes the notes it holds rather than giving new ones.
        () => ({ list: list(tab), notes: { ...notes(tab) } }),
        (saving) => {
          notesSaves.add(saving);
          void saving.then(() => notesSaves.delete(saving));
        },
      );
    notesEditors.set(tab, editor);
    return editor;
  };
  return {
    checkDraft: (tab: TabId): CheckDraft => {
      const draft = checkDrafts.get(tab) ?? createCheckDraft();
      checkDrafts.set(tab, draft);
      return draft;
    },
    notesEditor,
    notesSaved,
    /** Saves at once what is typed in every tab's notes, and what is typed meanwhile. */
    saveNotes: (): Promise<void> => {
      for (const editor of notesEditors.values()) editor.saveAll();
      return notesSaved();
    },
    /** Drops what was typed for a closed tab, but for notes that aren't saved. */
    forget: (tab: TabId) => {
      const editor = notesEditors.get(tab);
      if (editor?.leftWords()) closedEditors.set(tab, editor);
      checkDrafts.delete(tab);
      notesEditors.delete(tab);
      forgetNews(tab);
    },
    /** The closed tab is back as `tab`, and so are the notes it couldn't save. */
    cameBack: (closed: TabId, tab: TabId) => {
      const words = closedEditors.get(closed)?.leftWords();
      closedEditors.delete(closed);
      if (words) notesEditor(tab).bringBack(words);
    },
    notes,
    /** Whether the chat changed this card and it hasn't been on screen since. */
    changedByChat: (tab: TabId, card: ChatCard): boolean =>
      news().has(`${String(tab)} ${card}`),
    /** It is on screen. */
    seen: (tab: TabId, card: ChatCard) => {
      setNews(tab, card, false);
    },
    byHand: (tab: TabId): boolean => view.lists[tab]?.byHand === true,
    items: (tab: TabId): readonly CheckItem[] => view.lists[tab]?.items ?? [],
    /** Which list that is, for a change to name; 0 is a new tab's first. */
    list,
    show,
    setShow,
    label: (tab: TabId) => labels().get(tab)?.label,
    setLabel,
    notice: () => view.notice,
    off: () => view.off,
  };
}

export type Checklists = ReturnType<typeof createChecklists>;
