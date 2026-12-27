import { onCleanup, onMount } from "solid-js";
import { Button } from "./ui/Button";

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
    <div class="discard-ask" role="alertdialog" aria-label="Unsaved changes">
      <p>Discard your changes?</p>
      <div class="confirm-actions">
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
      </div>
    </div>
  );
}
