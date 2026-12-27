import { createSignal, onCleanup, Show } from "solid-js";

import { endsNow } from "./closing";
import type { TabId } from "./tree";
import { Button } from "./ui/Button";
import { NoteBar } from "./ui/NoteBar";

/** Says a chat started by hand can't send messages, and offers to reopen it as a Claude tab, asking first when that would end work. */
export function HandNote(props: { tab: TabId; onReopen: () => void }) {
  const [asking, setAsking] = createSignal<string>();
  const [looking, setLooking] = createSignal(false);
  let gone = false;
  onCleanup(() => {
    gone = true;
  });
  const reopen = () => {
    setLooking(true);
    void endsNow(props.tab).then((ending) => {
      if (gone) return;
      setLooking(false);
      if (ending === undefined) props.onReopen();
      else setAsking(ending);
    });
  };
  return (
    <NoteBar
      role="status"
      class="hand-bar"
      text={
        <Show
          when={asking()}
          fallback="Started by hand: messages need a Claude tab."
        >
          {(ending) => <>{ending()} Stop it and reopen?</>}
        </Show>
      }
    >
      <Show
        when={asking() !== undefined}
        fallback={
          <Button size="small" disabled={looking()} onClick={reopen}>
            Reopen as Claude tab
          </Button>
        }
      >
        <Button
          kind="primary"
          size="small"
          onClick={() => {
            props.onReopen();
          }}
        >
          Stop and reopen
        </Button>
        <Button
          size="small"
          onClick={() => {
            setAsking(undefined);
          }}
        >
          Cancel
        </Button>
      </Show>
    </NoteBar>
  );
}
