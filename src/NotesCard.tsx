import {
  createEffect,
  createSignal,
  on,
  onCleanup,
  Show,
  untrack,
} from "solid-js";

import { Card } from "./Cards";
import { changeNotes, type Checklists } from "./checklist";
import type { PanelState } from "./panelPrefs";
import type { TabId } from "./tree";
import { Actions } from "./ui/Ask";
import { Button } from "./ui/Button";
import { Note, TextArea } from "./ui/Form";

/** The core refuses more. In characters, as it counts them. */
const MOST_NOTES = 4000;
const SAVE_MS = 400;
/** This long after a key the user still counts as typing, so the text isn't changed under them. */
const TYPING_MS = 3000;

/** The notes of a tab's chat: one text that is saved as it is typed, while Claude may write it too. */
export function NotesCard(props: {
  tab: TabId;
  lists: Checklists;
  state: PanelState;
  /** The chat's program, as its line about the notes names it. */
  program: "Claude" | "Gemini";
  /** The shown tab is a running chat that can be typed into. */
  canType: boolean;
  /** Types into it, never with Enter. */
  onType: (text: string) => void;
}) {
  const byHand = () => props.lists.byHand(props.tab);
  const text = () => props.lists.notes(props.tab).text.trim();
  return (
    <Card
      id="notes"
      title="Notes"
      meta={props.lists.off() === null ? undefined : "Off"}
      state={props.state}
    >
      <Show
        when={props.lists.off() === null}
        fallback={<Note>{props.lists.off()}</Note>}
      >
        <NotesField
          tab={props.tab}
          lists={props.lists}
          program={props.program}
          byHand={byHand()}
        />
        <Show when={byHand() && text() !== ""}>
          <div class="notes-type">
            <Note>{props.program} doesn't get these by itself here.</Note>
            <Button
              size="small"
              disabled={!props.canType}
              title={
                props.canType
                  ? "Types the notes into the chat for you to send"
                  : "Open the running chat to type them in"
              }
              onClick={() => {
                props.onType(`Notes for this chat:\n${text()}`);
              }}
            >
              Type into chat
            </Button>
          </div>
        </Show>
      </Show>
    </Card>
  );
}

function NotesField(props: {
  tab: TabId;
  lists: Checklists;
  program: string;
  byHand: boolean;
}) {
  // The card is made anew for each tab, so what it is about is read once.
  const [tab, lists] = untrack(() => [props.tab, props.lists] as const);
  // Read out here, since the store changes the notes it holds rather than giving new ones.
  const newest = () => {
    const { text, version } = lists.notes(tab);
    return { text, version };
  };
  const kept = lists.notesDrafts.get(tab);
  lists.notesDrafts.delete(tab);
  const [text, setText] = createSignal(kept?.text ?? untrack(newest).text);
  const [error, setError] = createSignal<string>();
  // Somebody else's words that wait for the user to choose.
  const [theirs, setTheirs] = createSignal<string>();
  // The version the words in the field were made on, and its text.
  let base = kept?.version ?? untrack(newest).version;
  let saved = kept?.saved ?? untrack(newest).text;
  let typedAt = 0;
  let saving = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let field: HTMLTextAreaElement | undefined;

  const dirty = () => untrack(text) !== saved;
  const over = () => Math.max(0, Array.from(text()).length - MOST_NOTES);

  const take = (notes: { text: string; version: string }) => {
    clearTimeout(timer);
    [base, saved] = [notes.version, notes.text];
    setTheirs(undefined);
    setError(undefined);
    if (untrack(text) === notes.text) return;
    const at = field?.selectionStart ?? 0;
    setText(notes.text);
    if (field && document.activeElement === field)
      field.setSelectionRange(at, at);
  };

  /** Brings the field and the newest notes together: it takes them, or offers them when words would be lost. */
  const settle = () => {
    // What arrives while a save is under way may be that save's own.
    if (saving) return;
    const now = untrack(newest);
    if (now.version === base) {
      setTheirs(undefined);
      return;
    }
    const typing =
      document.activeElement === field && Date.now() - typedAt < TYPING_MS;
    if (now.text === untrack(text) || (!dirty() && !typing)) take(now);
    else {
      clearTimeout(timer);
      setTheirs(now.text);
    }
  };

  const save = async () => {
    clearTimeout(timer);
    if (saving || !dirty() || untrack(theirs) !== undefined || untrack(over))
      return;
    saving = true;
    const sent = untrack(text);
    try {
      base = await changeNotes(tab, lists.list(tab), sent, base);
      saved = sent;
      setError(undefined);
    } catch (failure: unknown) {
      // Refused for newer notes, which are offered below; anything else is told.
      if (untrack(newest).version === base) setError(String(failure));
    }
    saving = false;
    settle();
    if (untrack(error) === undefined && dirty()) later();
  };
  const later = () => {
    clearTimeout(timer);
    timer = setTimeout(() => void save(), SAVE_MS);
  };

  createEffect(on([newest, () => lists.list(tab)], settle, { defer: true }));
  onCleanup(() => {
    clearTimeout(timer);
    if (!dirty()) return;
    const draft = { text: text(), saved, version: base };
    lists.notesDrafts.set(tab, draft);
    if (saving || theirs() !== undefined || over() > 0) return;
    changeNotes(tab, lists.list(tab), draft.text, base).then(
      () => {
        if (lists.notesDrafts.get(tab) === draft) lists.notesDrafts.delete(tab);
      },
      // The words wait in the draft, and the card says why once it is back.
      () => undefined,
    );
  });
  if (kept) later();

  return (
    <div class="notes">
      <TextArea
        class="notes-field"
        aria-label="Notes"
        placeholder={
          props.byHand
            ? "Notes for this chat."
            : `Notes for this chat. ${props.program} gets them again after each compaction.`
        }
        autocomplete="off"
        spellcheck={false}
        rows={6}
        value={text()}
        ref={(el) => {
          field = el;
        }}
        onInput={(event) => {
          typedAt = Date.now();
          setText(event.currentTarget.value);
          later();
        }}
        onBlur={() => void save()}
      />
      <Show when={over() > 0}>
        <p class="error" role="alert">
          Not saved: notes are at most {MOST_NOTES} characters, and these have{" "}
          {over()} too many.
        </p>
      </Show>
      <Show when={error()}>
        {(message) => (
          <p class="error" role="alert">
            {message()}
          </p>
        )}
      </Show>
      <Show when={theirs() !== undefined}>
        <div class="notes-other" role="group" aria-label="Newer notes">
          <Note role="status">The notes were changed meanwhile. They say:</Note>
          <pre>{theirs() === "" ? "(empty)" : theirs()}</pre>
          <Actions end>
            <Button
              size="small"
              onClick={() => {
                base = newest().version;
                setTheirs(undefined);
                void save();
              }}
            >
              Keep mine
            </Button>
            <Button
              size="small"
              onClick={() => {
                take(newest());
              }}
            >
              Use these
            </Button>
          </Actions>
        </div>
      </Show>
    </div>
  );
}
