import { invoke } from "@tauri-apps/api/core";
import { createSignal, untrack } from "solid-js";

import type { Notes } from "./checklist";
import type { TabId } from "./tree";

/** The core refuses more. In characters, as it counts them. */
export const MOST_NOTES = 4000;
const SAVE_MS = 400;
/** This long after a key the user still counts as typing, so the text isn't changed under them. */
const TYPING_MS = 3000;

/** The notes a tab shows now, and whose they are. */
interface ShownNotes {
  /** Another number once the tab shows another chat's. */
  list: number;
  notes: Notes;
}

/** The notes there are now, while the field holds words that aren't saved. */
interface Other {
  text: string;
  /** They are those of another chat, which the tab went on to. */
  moved: boolean;
}

/** Words that couldn't be saved before their tab closed. */
interface LeftWords {
  text: string;
  /** The notes they were typed on. */
  notes: Notes;
  /** The tab had gone on to another chat than theirs. */
  moved: boolean;
  /** The choice still open, without which words equal to those notes would count as saved. */
  other: Other | undefined;
}

/** No list's number, so words from another chat are never taken for this one's. */
const NO_LIST = -1;

/** The notes' version after the change; refused when they are not the ones named by `version`, so no words are lost. */
function changeNotes(
  tab: TabId,
  list: number,
  text: string,
  version: string,
): Promise<string> {
  return invoke("notes_change", { tab, list, text, version });
}

/** One tab's notes as they are typed and saved. It outlives its card, so words not saved yet and a save under way have one owner. */
export function createNotesEditor(
  tab: TabId,
  shown: () => ShownNotes,
  /** Hears of each save as it starts; the promise never rejects. */
  onSave: (saving: Promise<void>) => void,
) {
  // What the words in the field were made on.
  let from = untrack(shown);
  const [text, setText] = createSignal(from.notes.text);
  const [error, setError] = createSignal<string>();
  const [other, setOther] = createSignal<Other>();
  let typedAt = 0;
  let saving = false;
  let underWay: Promise<void> = Promise.resolve();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let field: HTMLTextAreaElement | undefined;

  const over = () => Math.max(0, Array.from(text()).length - MOST_NOTES);
  const typed = () => untrack(text) !== from.notes.text;
  /** Whether the field holds words that would be lost if it showed something else. */
  const unsaved = () => typed() || untrack(other) !== undefined;

  const take = (now: ShownNotes) => {
    clearTimeout(timer);
    from = now;
    setOther(undefined);
    setError(undefined);
    if (untrack(text) === now.notes.text) return;
    const at = field?.selectionStart ?? 0;
    setText(now.notes.text);
    if (field && document.activeElement === field)
      field.setSelectionRange(at, at);
  };

  const later = () => {
    clearTimeout(timer);
    timer = setTimeout(save, SAVE_MS);
  };

  /** Brings the field and the notes there are now together: it takes them, or offers them when words would be lost. */
  const settle = () => {
    // What arrives while a save is under way may be that save's own.
    if (saving) return;
    const now = untrack(shown);
    const moved = now.list !== from.list;
    const same =
      now.notes.version === from.notes.version ||
      now.notes.text === from.notes.text;
    if (!moved && same) {
      // Only the version, since the core may keep the text without its hidden characters.
      from.notes.version = now.notes.version;
      if (untrack(other) === undefined) return;
      setOther(undefined);
      if (typed()) later();
      return;
    }
    const typing =
      document.activeElement === field && Date.now() - typedAt < TYPING_MS;
    if (now.notes.text === untrack(text) || (!unsaved() && (moved || !typing)))
      take(now);
    else {
      clearTimeout(timer);
      setError(undefined);
      setOther({ text: now.notes.text, moved });
    }
  };

  const send = async () => {
    saving = true;
    const sent = untrack(text);
    const { list, notes } = from;
    try {
      const version = await changeNotes(tab, list, sent, notes.version);
      from = { list, notes: { text: sent, version } };
      setError(undefined);
    } catch (failure: unknown) {
      const now = untrack(shown);
      // Refused for newer notes or another chat, which are offered below; anything else is told.
      if (now.list === list && now.notes.version === notes.version)
        setError(String(failure));
    }
    saving = false;
    settle();
    if (untrack(error) === undefined && typed()) later();
  };
  /** Saves what is typed, only ever to the chat it was typed for. */
  const maySave = () =>
    !saving && typed() && untrack(other) === undefined && untrack(over) === 0;
  const start = () => {
    clearTimeout(timer);
    underWay = send();
  };
  const save = () => {
    clearTimeout(timer);
    if (!maySave()) return;
    start();
    onSave(underWay);
  };
  const untilSaved = async () => {
    clearTimeout(timer);
    while (saving || maySave()) {
      if (!saving) start();
      await underWay;
      // Another try would only fail again, and this has to end.
      if (untrack(error) !== undefined) return;
    }
  };
  /** Saves at once, and what is typed meanwhile too: it ends with nothing unsaved, or once a save fails or isn't allowed. */
  const saveAll = () => {
    onSave(untilSaved());
  };

  return {
    text,
    /** How many characters too many it holds. */
    over,
    error,
    other,
    settle,
    save,
    saveAll,
    type: (next: string) => {
      typedAt = Date.now();
      setText(next);
      later();
    },
    /** The user's words go over the notes there are now. */
    keepMine: () => {
      from = untrack(shown);
      setOther(undefined);
      save();
    },
    useOther: () => {
      take(untrack(shown));
    },
    /** What a tab that comes back still has to save. */
    leftWords: (): LeftWords | undefined =>
      unsaved()
        ? {
            text: untrack(text),
            notes: { ...from.notes },
            moved: untrack(shown).list !== from.list,
            other: untrack(other),
          }
        : undefined,
    /** This tab is the closed one again, so its words are saved, or offered beside the notes there are now. */
    bringBack: (words: LeftWords) => {
      if (unsaved()) return;
      from = {
        list: words.moved ? NO_LIST : untrack(shown).list,
        notes: words.notes,
      };
      setText(words.text);
      setOther(words.other);
      settle();
      if (typed()) later();
    },
    /** Its card is on the page. */
    opened: () => {
      settle();
      if (typed()) later();
    },
    shownIn: (el: HTMLTextAreaElement) => {
      field = el;
    },
    /** Its card leaves the page. */
    left: () => {
      field = undefined;
      saveAll();
    },
  };
}

export type NotesEditor = ReturnType<typeof createNotesEditor>;
