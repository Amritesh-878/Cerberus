import { createSignal, onCleanup, untrack } from "solid-js";

import type { PanelCard, PanelTab } from "./accounts";
import type { PanelState } from "./panelPrefs";
import { dropCursor, guardPress, holdCursor } from "./pressGuard";

// Past this many pixels a press on a card's header moves the card, not toggles it.
const CARD_DRAG_PX = 6;

/** Where a dragged card would land: in front of `before`, or at the end, after the `last` card on screen. */
interface CardSpot {
  before: PanelCard | null;
  last: PanelCard | undefined;
  /** The panel tab whose name the card is held over. */
  over?: PanelTab;
}

/** The card being dragged by its header, and its spot. */
const [cardDrag, setCardDrag] = createSignal<CardSpot & { card: PanelCard }>();

function cardsBeside(head: HTMLElement): HTMLElement[] {
  return [
    ...(head
      .closest(".panel-cards")
      ?.querySelectorAll<HTMLElement>(":scope > .card:not([hidden])") ?? []),
  ];
}

/** The panel tab whose name is at this point. */
function tabAt(head: HTMLElement, x: number, y: number): PanelTab | undefined {
  const names =
    head.closest(".panel")?.querySelectorAll<HTMLElement>("[data-panel-tab]") ??
    [];
  const found = [...names].find((name) => {
    const box = name.getBoundingClientRect();
    return x >= box.left && x < box.right && y >= box.top && y < box.bottom;
  });
  return found?.dataset.panelTab as PanelTab | undefined;
}

/** In front of the card whose upper half is below `y`, among the panel's cards on screen; none means the end. */
function spotAt(head: HTMLElement, x: number, y: number): CardSpot {
  const cards = cardsBeside(head).sort(
    (a, b) => a.getBoundingClientRect().top - b.getBoundingClientRect().top,
  );
  const found = cards.find((card) => {
    const box = card.getBoundingClientRect();
    return y < box.top + box.height / 2;
  });
  return {
    before: (found?.dataset.card as PanelCard | undefined) ?? null,
    last: cards.at(-1)?.dataset.card as PanelCard | undefined,
    over: tabAt(head, x, y),
  };
}

/** The line a card shows while another is dragged: above it, or below the last one for the end. */
export function dropMark(id: PanelCard): "before" | "after" | undefined {
  const drag = cardDrag();
  if (drag === undefined || drag.card === id || drag.over) return undefined;
  if (drag.before === id) return "before";
  return drag.before === null && drag.last === id ? "after" : undefined;
}

/** Whether the card held over this tab's name would move there. */
export function dropsInto(tab: PanelTab, state: PanelState): boolean {
  const drag = cardDrag();
  return drag?.over === tab && state.tabOf(drag.card) !== tab;
}

export function isDragged(id: PanelCard): boolean {
  return cardDrag()?.card === id;
}

/** Where Alt+Up or Alt+Down puts a card among those shown: in front of which one, `null` for the end, or nothing at either end. */
export function stepOf(
  head: HTMLElement,
  id: PanelCard,
  step: 1 | -1,
  state: PanelState,
): PanelCard | null | undefined {
  const ids = cardsBeside(head)
    .map((card) => card.dataset.card as PanelCard)
    .sort((a, b) => state.orderOf(a) - state.orderOf(b));
  const at = ids.indexOf(id);
  if (step === -1) return ids[at - 1];
  return at + 1 >= ids.length ? undefined : (ids[at + 2] ?? null);
}

const FOLLOWED = ["pointermove", "pointerup", "pointercancel"] as const;

/** Pointer handlers that let a card's header drag it to another place in the panel. */
export function headerDrag(id: PanelCard, state: PanelState) {
  let start: { pointer: number; y: number; head: HTMLElement } | undefined;
  let moved = false;
  const stop = () => {
    for (const type of FOLLOWED) window.removeEventListener(type, follow, true);
    start = undefined;
    // Every card stops on unmount; only the card being dragged may drop the drag.
    if (untrack(cardDrag)?.card === id) {
      setCardDrag(undefined);
      dropCursor();
    }
  };
  // Followed on the window, never by pointer capture: WebView2 sends the click after a captured press to the header, not the title.
  function follow(event: PointerEvent) {
    if (event.pointerId !== start?.pointer) return;
    // A move with no button held means the release happened outside the window, so the drag ends and the card stays.
    if (
      event.type === "pointercancel" ||
      (event.type === "pointermove" && event.buttons === 0)
    ) {
      stop();
      // No click follows a drag that ended this way, so the title's next one (Enter or Space) is a real one.
      moved = false;
      return;
    }
    if (event.type === "pointerup") {
      const drop = cardDrag();
      stop();
      if (moved && drop?.over) {
        state.sendCard(drop.card, drop.over);
      } else if (moved && drop && drop.before !== drop.card) {
        state.moveCard(drop.card, drop.before ?? undefined);
      }
      // Only the click this release makes is the drag's own; one released off the title makes none.
      setTimeout(() => {
        moved = false;
      }, 0);
      return;
    }
    if (!moved && Math.abs(event.clientY - start.y) < CARD_DRAG_PX) return;
    if (!moved) holdCursor("grabbing");
    moved = true;
    setCardDrag({
      card: id,
      ...spotAt(start.head, event.clientX, event.clientY),
    });
  }
  onCleanup(stop);
  return {
    onPointerDown: (event: PointerEvent & { currentTarget: HTMLElement }) => {
      // A button in the header other than the title does its own job.
      const button = (event.target as Element).closest("button");
      if (button && !button.classList.contains("card-title")) return;
      if (event.button !== 0 || event.pointerType === "touch") return;
      stop();
      start = {
        pointer: event.pointerId,
        y: event.clientY,
        head: event.currentTarget,
      };
      moved = false;
      guardPress(event.pointerId);
      for (const type of FOLLOWED) window.addEventListener(type, follow, true);
    },
    /** True once after a drag, for the click on the title that ends it. */
    swallowClick: () => {
      const was = moved;
      moved = false;
      return was;
    },
  };
}
