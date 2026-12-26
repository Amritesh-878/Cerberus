import type { Terminal } from "@xterm/xterm";

export const CELL_WIDTH = 8;
export const CELL_HEIGHT = 17;

/** happy-dom lays nothing out, so this gives xterm's cells a size; the returned function takes it away. */
export function sizeCells(): () => void {
  const proto = HTMLElement.prototype;
  const measured = (name: string, value: number) => {
    const own = Object.getOwnPropertyDescriptor(proto, name);
    Object.defineProperty(proto, name, {
      configurable: true,
      get(this: HTMLElement) {
        // xterm measures 32 characters at once.
        return this.classList.contains("xterm-char-measure-element")
          ? value
          : 0;
      },
    });
    return () => {
      if (own) Object.defineProperty(proto, name, own);
    };
  };
  const undo = [
    measured("offsetWidth", CELL_WIDTH * 32),
    measured("offsetHeight", CELL_HEIGHT),
  ];
  return () => {
    undo.forEach((put) => {
      put();
    });
  };
}

/** Lays the terminal's screen out at the window's corner. */
export function layOutScreen(term: Terminal): HTMLElement {
  const screen = term.element?.querySelector<HTMLElement>(".xterm-screen");
  if (!screen) throw new Error("the terminal is not open");
  // xterm takes the padding off a pointer's place, and happy-dom gives none as "".
  screen.style.padding = "0px";
  screen.getBoundingClientRect = () =>
    new DOMRect(0, 0, term.cols * CELL_WIDTH, term.rows * CELL_HEIGHT);
  return screen;
}
