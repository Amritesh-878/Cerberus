import { createEffect, createMemo, on, onCleanup } from "solid-js";

/** Where the window is, which decides how often anything on disk is looked at. */
export interface Place {
  focused: () => boolean;
  minimized: () => boolean;
}

/** Looks every `front` ms while the window has the focus and every `behind` ms while another has it, as it may still show on a second screen. Minimized it never looks. Back in front or on screen, it looks at once. */
export function createLooking(
  look: () => void,
  every: { front: number; behind: number },
  place: Place,
): void {
  const gap = createMemo(() => {
    if (place.minimized()) return undefined;
    return place.focused() ? every.front : every.behind;
  });
  createEffect(
    on(gap, (ms, before, started: boolean | undefined) => {
      if (ms === undefined) return true;
      if (started && (before === undefined || ms < before)) look();
      const timer = setInterval(() => {
        if (!document.hidden) look();
      }, ms);
      onCleanup(() => {
        clearInterval(timer);
      });
      return true;
    }),
  );
}
