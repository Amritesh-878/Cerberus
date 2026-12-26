import { type Accessor, createSignal, onCleanup } from "solid-js";

/** Whether Shift is held in this window; false once the window loses focus, where its release would be missed. */
export function createShiftHeld(): Accessor<boolean> {
  const [held, setHeld] = createSignal(false);
  // Pointer moves count too, for a Shift pressed before the window had focus.
  const read = (event: KeyboardEvent | PointerEvent) => {
    setHeld(event.shiftKey && document.hasFocus());
  };
  const drop = () => {
    setHeld(false);
  };
  window.addEventListener("keydown", read, true);
  window.addEventListener("keyup", read, true);
  window.addEventListener("pointermove", read, true);
  window.addEventListener("blur", drop);
  onCleanup(() => {
    window.removeEventListener("keydown", read, true);
    window.removeEventListener("keyup", read, true);
    window.removeEventListener("pointermove", read, true);
    window.removeEventListener("blur", drop);
  });
  return held;
}
