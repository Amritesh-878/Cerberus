import { createSignal, onCleanup, Show } from "solid-js";

import { endsNow } from "./closing";
import type { TabId } from "./tree";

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
    <div class="hand-bar" role="status">
      <Show
        when={asking()}
        fallback={
          <>
            <span>Started by hand: messages need a Claude tab.</span>
            <button type="button" disabled={looking()} onClick={reopen}>
              Reopen as Claude tab
            </button>
          </>
        }
      >
        {(ending) => (
          <>
            <span>{ending()} Stop it and reopen?</span>
            <span class="hand-actions">
              <button
                type="button"
                onClick={() => {
                  props.onReopen();
                }}
              >
                Stop and reopen
              </button>
              <button
                type="button"
                class="secondary"
                onClick={() => {
                  setAsking(undefined);
                }}
              >
                Cancel
              </button>
            </span>
          </>
        )}
      </Show>
    </div>
  );
}
