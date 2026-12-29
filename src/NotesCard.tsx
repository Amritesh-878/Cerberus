import { createEffect, on, onCleanup, Show, untrack } from "solid-js";

import { Card } from "./Cards";
import type { Checklists } from "./checklist";
import { MOST_NOTES } from "./notesEditor";
import type { PanelState } from "./panelPrefs";
import type { TabId } from "./tree";
import { Actions } from "./ui/Ask";
import { Button } from "./ui/Button";
import { Note, TextArea } from "./ui/Form";

interface NotesProps {
  tab: TabId;
  lists: Checklists;
  /** The chat's program, as its line about the notes names it. */
  program: "Claude" | "Gemini";
  /** The shown tab is a running chat that can be typed into. */
  canType: boolean;
  /** Types into it, never with Enter. */
  onType: (text: string) => void;
}

/** The notes of a tab's chat: one text that is saved as it is typed, while Claude may write it too. */
export function NotesCard(props: NotesProps & { state: PanelState }) {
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
        <NotesField {...props} />
      </Show>
    </Card>
  );
}

function NotesField(props: NotesProps) {
  // The card is made anew for each tab, so what it is about is read once.
  const [tab, lists] = untrack(() => [props.tab, props.lists] as const);
  const editor = lists.notesEditor(tab);
  untrack(editor.opened);
  createEffect(
    on(
      // The store changes the notes it holds rather than giving new ones, so what is in them is read.
      [() => lists.notes(tab).version, () => lists.list(tab)],
      editor.settle,
      { defer: true },
    ),
  );
  onCleanup(editor.left);
  const byHand = () => lists.byHand(tab);
  const words = () => editor.text().trim();

  return (
    <div class="notes">
      <TextArea
        class="notes-field"
        aria-label="Notes"
        placeholder={
          byHand()
            ? "Notes for this chat."
            : `Notes for this chat. ${props.program} gets them again after each compaction.`
        }
        autocomplete="off"
        spellcheck={false}
        rows={6}
        value={editor.text()}
        ref={editor.shownIn}
        onInput={(event) => {
          editor.type(event.currentTarget.value);
        }}
        onBlur={editor.save}
      />
      <Show when={editor.over() > 0}>
        <p class="error" role="alert">
          Not saved: notes are at most {MOST_NOTES} characters, and these have{" "}
          {editor.over()} too many.
        </p>
      </Show>
      <Show when={editor.error()}>
        {(message) => (
          <p class="error" role="alert">
            {message()}
          </p>
        )}
      </Show>
      <Show when={editor.other()}>
        {(other) => (
          <div class="notes-other" role="group" aria-label="Newer notes">
            <Note role="status">
              {other().moved
                ? "This tab went on to another chat before your text was saved. The notes there say:"
                : "The notes were changed meanwhile. They say:"}
            </Note>
            <pre>{other().text === "" ? "(empty)" : other().text}</pre>
            <Actions end>
              <Button size="small" onClick={editor.keepMine}>
                Keep mine
              </Button>
              <Button size="small" onClick={editor.useOther}>
                Use these
              </Button>
            </Actions>
          </div>
        )}
      </Show>
      <Show when={byHand() && words() !== ""}>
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
              props.onType(`Notes for this chat:\n${words()}`);
            }}
          >
            Type into chat
          </Button>
        </div>
      </Show>
    </div>
  );
}
