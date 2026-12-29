import type { Terminal } from "@xterm/xterm";

/** The code a browser gives a key that an input method or the system takes first. */
const TAKEN_KEY = 229;
/** How text arrives that isn't being composed; WebKitGTK sends the second without starting a composition. */
const PUT_IN: readonly string[] = ["insertText", "insertFromComposition"];

/** Sends typed text to the program as it arrives and keeps it out of xterm's hidden text field, whose changes xterm would otherwise read back, late, as new text. */
export function sendTypedText(term: Terminal): () => void {
  const { element, textarea: field } = term;
  if (!element || !field) return () => undefined;
  let composing = false;
  /** Compositions that ended, which xterm still has to read from the field. */
  let ended = 0;
  /** Everything xterm still has to read from the field. */
  let unread = 0;
  /** The text that comes next is a key press's, which xterm sends itself. */
  let pressed = false;
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const soon = (run: () => void) => {
    const timer = setTimeout(() => {
      timers.delete(timer);
      run();
    }, 0);
    timers.add(timer);
  };
  // Text of a composition or a paste does go into the field, and must not stay there.
  const empty = () => {
    if (!composing && unread === 0 && field.value !== "") field.value = "";
  };
  const emptyOnceRead = (read?: () => void) => {
    unread++;
    soon(() => {
      unread--;
      read?.();
      empty();
    });
  };
  const stop = new AbortController();
  // Capture runs before xterm's own listeners on the field.
  const before = { capture: true, signal: stop.signal };
  // Bubbling runs after them, so its timers fire once xterm's have read the field.
  const after = { signal: stop.signal };

  element.addEventListener(
    "beforeinput",
    (event) => {
      if (composing || ended > 0 || event.data === null) return;
      if (!PUT_IN.includes(event.inputType)) return;
      event.preventDefault();
      if (!pressed) term.input(event.data);
      pressed = false;
    },
    before,
  );
  element.addEventListener("keypress", () => (pressed = true), before);
  element.addEventListener("keyup", () => (pressed = false), before);
  element.addEventListener(
    "keydown",
    () => {
      pressed = false;
      empty();
    },
    before,
  );
  element.addEventListener(
    "keydown",
    (event) => {
      // eslint-disable-next-line @typescript-eslint/no-deprecated -- `key` doesn't tell these keys apart on every system.
      if (event.keyCode === TAKEN_KEY) emptyOnceRead();
    },
    after,
  );
  // Before the next key, since an input method can lose its place when the field changes under it.
  element.addEventListener(
    "input",
    () => {
      soon(empty);
    },
    before,
  );
  element.addEventListener(
    "compositionstart",
    () => (composing = true),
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
  element.addEventListener(
    "compositionend",
    () => {
      ended++;
      emptyOnceRead(() => ended--);
    },
    after,
  );
  return () => {
    stop.abort();
    timers.forEach(clearTimeout);
  };
}
