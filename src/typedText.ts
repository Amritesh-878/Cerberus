import type { Terminal } from "@xterm/xterm";

/** The code a browser gives a key that an input method or the system takes first. */
const TAKEN_KEY = 229;

/** Keeps xterm's hidden text field empty: capitals, spaces, pastes and composed text stay in it after they are sent, and a later change to them makes xterm send it all again. */
export function emptyTypedText(term: Terminal): () => void {
  const { element, textarea: field } = term;
  if (!element || !field) return () => undefined;
  // Text being composed, and text xterm still has to read a moment after the event, must stay.
  let composing = false;
  let unread = 0;
  const empty = () => {
    if (!composing && unread === 0 && field.value !== "") field.value = "";
  };
  const emptyOnceRead = () => {
    unread++;
    setTimeout(() => {
      unread--;
      empty();
    }, 0);
  };
  const stop = new AbortController();
  // Capture runs before xterm's own listeners on the field.
  const before = { capture: true, signal: stop.signal };
  // Bubbling runs after them, so this timer fires once xterm's has read the field.
  const after = { signal: stop.signal };

  element.addEventListener("keydown", empty, before);
  element.addEventListener(
    "keydown",
    (event) => {
      // eslint-disable-next-line @typescript-eslint/no-deprecated -- `key` doesn't tell these keys apart on every system.
      if (event.keyCode === TAKEN_KEY) emptyOnceRead();
    },
    after,
  );
  // Before the next key, since an input method can lose its place when the field changes under it.
  element.addEventListener("input", () => setTimeout(empty, 0), before);
  element.addEventListener(
    "compositionstart",
    () => {
      composing = true;
    },
    before,
  );
  element.addEventListener(
    "compositionend",
    (event) => {
      // WebKit can end a composition that never started, and xterm would send from where an older one began.
      if (!composing) event.stopPropagation();
      composing = false;
    },
    before,
  );
  element.addEventListener("compositionend", emptyOnceRead, after);
  element.addEventListener(
    "beforeinput",
    (event) => {
      // WebKitGTK's text from such a composition; xterm would find it only by that same older place.
      if (composing || event.inputType !== "insertFromComposition") return;
      event.preventDefault();
      if (event.data) term.input(event.data);
    },
    before,
  );
  return () => {
    stop.abort();
  };
}
