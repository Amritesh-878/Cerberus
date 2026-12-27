import { onCleanup, onMount } from "solid-js";
import { Button } from "./ui/Button";
import { Actions, Ask } from "./ui/Ask";

/** Asks before a dialog with unsaved changes closes by Escape or its backdrop. */
export function DiscardAsk(props: {
  onDiscard: () => void;
  onKeep: () => void;
}) {
  let keep: HTMLButtonElement | undefined;
  // Keep editing is the safe answer, so Enter lands there; closing gives focus back to the field it came from.
  onMount(() => {
    const before = document.activeElement;
    keep?.focus();
    onCleanup(() => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    });
  });
  return (
    <Ask role="alertdialog" label="Unsaved changes" class="discard-ask">
      <p>Discard your changes?</p>
      <Actions>
        <Button
          kind="primary"
          size="small"
          ref={(el) => {
            keep = el;
          }}
          onClick={() => {
            props.onKeep();
          }}
        >
          Keep editing
        </Button>
        <Button
          size="small"
          onClick={() => {
            props.onDiscard();
          }}
        >
          Discard
        </Button>
      </Actions>
    </Ask>
  );
}
