// A move with no button held ends the press too, since a release outside the window is never seen.
const ENDS = ["pointerup", "pointercancel", "pointermove"] as const;

const PRESSED = "pressed";
const GRABBING = "grabbing";
const RESIZING = "resizing";

// The pointer that is down; another finger or pen ends nothing.
let owner: number | undefined;

function release(): void {
  document.documentElement.classList.remove(PRESSED, GRABBING, RESIZING);
  for (const type of ENDS) window.removeEventListener(type, check, true);
  owner = undefined;
}

function check(event: PointerEvent): void {
  if (event.pointerId !== owner) return;
  if (event.type !== "pointermove" || event.buttons === 0) release();
}

/** Call on the press that may start a drag: nothing on the page can be selected until the button is up. */
export function guardPress(pointer: number): void {
  document.documentElement.classList.add(PRESSED);
  owner = pointer;
  for (const type of ENDS) window.addEventListener(type, check, true);
}

/** Keeps one pointer shape for the whole drag, whatever it passes over. */
export function holdCursor(cursor: "grabbing" | "resizing"): void {
  document.documentElement.classList.add(cursor);
}

/** Puts the pointer back when a drag is cancelled with the button still down. */
export function dropCursor(): void {
  document.documentElement.classList.remove(GRABBING, RESIZING);
}
