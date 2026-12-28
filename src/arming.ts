import { type Accessor, createEffect, createSignal, onCleanup } from "solid-js";

/** So a click meant for what was in the same place before decides nothing. */
export const ARM_MS = 700;

/** Whether what `shown` names has been on screen long enough for a click to be meant for it. */
export function createArmed(shown: Accessor<unknown>): Accessor<boolean> {
  const [armed, setArmed] = createSignal<unknown>();
  createEffect(() => {
    const now = shown();
    if (now === undefined) return;
    const arming = setTimeout(() => setArmed(() => now), ARM_MS);
    onCleanup(() => {
      clearTimeout(arming);
      setArmed(undefined);
    });
  });
  // Compared, so the first moment of the next one is never armed by the one before.
  return () => shown() !== undefined && armed() === shown();
}
