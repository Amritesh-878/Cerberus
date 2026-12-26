import { createSignal, Show } from "solid-js";

/** Says a chat started by hand can't send messages, and offers to reopen it as a Claude tab, asking first in the middle of a turn. */
export function HandNote(props: { midTurn: boolean; onReopen: () => void }) {
  const [asking, setAsking] = createSignal(false);
  return (
    <div class="hand-bar" role="status">
      <Show
        when={asking()}
        fallback={
          <>
            <span>Started by hand: messages need a Claude tab.</span>
            <button
              type="button"
              onClick={() => {
                if (props.midTurn) setAsking(true);
                else props.onReopen();
              }}
            >
              Reopen as Claude tab
            </button>
          </>
        }
      >
        <span>Claude hasn't finished its turn. Stop it and reopen?</span>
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
            onClick={() => setAsking(false)}
          >
            Cancel
          </button>
        </span>
      </Show>
    </div>
  );
}
