import { createSignal } from "solid-js";

import type { TabDragEvents } from "./tabDrag";

/** The side of a row the dragged one would land on. */
export type Mark = "before" | "after";

/** Where one step up or down puts a row: in front of which one, `null` for the end, or nothing at either end. */
export function nudge(
  rows: readonly { id: number }[],
  id: number,
  step: 1 | -1,
): number | null | undefined {
  const at = rows.findIndex((row) => row.id === id);
  if (at === -1) return undefined;
  if (step === -1) return rows[at - 1]?.id;
  if (at + 1 >= rows.length) return undefined;
  return rows[at + 2]?.id ?? null;
}

/** Dragging the rows of one list into another order; each row carries its id in `data-item`. */
export function createListDrag(props: {
  rows: () => readonly { id: number }[];
  list: () => HTMLElement | undefined;
  /** Puts `id` in front of `before`; `null` is the end. */
  move: (id: number, before: number | null) => void;
}) {
  const [drag, setDrag] = createSignal<{ id: number; before: number | null }>();
  /** In front of the row whose upper half is below `y`; `null` is the end. */
  const spotAt = (y: number): number | null => {
    const all = [
      ...(props.list()?.querySelectorAll<HTMLElement>("[data-item]") ?? []),
    ];
    const found = all.find((row) => {
      const box = row.getBoundingClientRect();
      return y < box.top + box.height / 2;
    });
    return found ? Number(found.dataset.item) : null;
  };
  /** Whether dropping there changes the order of what is shown. */
  const moves = (id: number, before: number | null) => {
    const at = props.rows().findIndex((row) => row.id === id);
    return before !== id && before !== (props.rows()[at + 1]?.id ?? null);
  };
  return {
    dragged: () => drag()?.id,
    /** Forgets a drag under way, for a list that became another one. */
    stop: () => {
      setDrag(undefined);
    },
    eventsOf: (id: number): TabDragEvents => ({
      move: (_, y) => setDrag({ id, before: spotAt(y) }),
      drop: (_, y) => {
        setDrag(undefined);
        const before = spotAt(y);
        if (moves(id, before)) props.move(id, before);
      },
      cancel: () => {
        setDrag(undefined);
      },
    }),
    markOf: (id: number): Mark | undefined => {
      const now = drag();
      if (!now || !moves(now.id, now.before)) return undefined;
      if (now.before === id) return "before";
      return now.before === null && props.rows().at(-1)?.id === id
        ? "after"
        : undefined;
    },
  };
}
