import type { KeyChord } from "./keys";
import { isEditable } from "./reloads";

type TypedKey = KeyChord & Pick<KeyboardEvent, "getModifierState">;

// A menu, dialog or question that is open anywhere has the keyboard, whatever holds the focus.
const LAYERS =
  '[role="dialog"], [role="alertdialog"], [role="menu"], .popover-backdrop';
// A service's output takes no typing, though xterm gives it a text box of its own.
const READ_ONLY = ".service-terminal";

/** Whether the key types a character: no shortcut, and not Enter, an arrow or any other named key. */
export function typesText(key: TypedKey): boolean {
  if (key.metaKey) return false;
  // AltGr types characters such as @ and reads as Ctrl+Alt on Windows.
  if ((key.ctrlKey || key.altKey) && !key.getModifierState("AltGraph"))
    return false;
  // A dead key or an input method's first key; what it makes lands wherever the focus is by then.
  if (key.key === "Dead" || key.key === "Process") return true;
  return /^.$/u.test(key.key);
}

/** Whether a key pressed with `focused` holding the focus belongs in the terminal instead. */
export function goesToTerminal(
  key: TypedKey,
  focused: Element | null,
  page: Document,
): boolean {
  if (!typesText(key) || page.querySelector(LAYERS)) return false;
  if (focused === null || focused === page.body) return true;
  if (focused.closest(READ_ONLY)) return true;
  // Space presses a focused button and picks in a list; letters pick in a select.
  if (key.key === " " || focused.closest("select")) return false;
  return !isEditable(focused);
}

/** Moves the focus to the shown terminal as a character is typed anywhere that takes none; the browser then types it there, once. */
export function followTyping(target: Window, focus: () => void): () => void {
  const onKey = (event: KeyboardEvent) => {
    const page = target.document;
    if (event.defaultPrevented) return;
    if (!goesToTerminal(event, page.activeElement, page)) return;
    // A read-only terminal would cancel the key, and it would be typed nowhere.
    if (page.activeElement?.closest(READ_ONLY)) event.stopPropagation();
    focus();
  };
  target.addEventListener("keydown", onKey, true);
  return () => {
    target.removeEventListener("keydown", onKey, true);
  };
}
