import { createSignal, onCleanup, Show } from "solid-js";

import { endsNow } from "./closing";
import type { TabId } from "./tree";
import { Button } from "./ui/Button";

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
            <Button size="small" disabled={looking()} onClick={reopen}>
              Reopen as Claude tab
            </Button>
          </>
        }
      >
        {(ending) => (
          <>
            <span>{ending()} Stop it and reopen?</span>
            <span class="hand-actions">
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
            </span>
          </>
        )}
      </Show>
    </div>
  );
}
