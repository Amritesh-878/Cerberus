import { onCleanup } from "solid-js";
import { createStore } from "solid-js/store";

/** Words shown for `ms` after they are said, one per id; newer words for an id take the older ones' place. */
export function createBriefly(ms: number) {
  const [said, setSaid] = createStore<Record<number, string | undefined>>({});
  const timers = new Map<number, ReturnType<typeof setTimeout>>();
  onCleanup(() => {
    for (const timer of timers.values()) clearTimeout(timer);
  });
  return {
    said: (id: number): string | undefined => said[id],
    say: (id: number, words: string): void => {
      clearTimeout(timers.get(id));
      setSaid(id, words);
      timers.set(
        id,
        setTimeout(() => {
          timers.delete(id);
          setSaid(id, undefined);
        }, ms),
      );
    },
  };
}
