import type { IBufferCell, ILinkHandler, Terminal } from "@xterm/xterm";

import { type Platform, PLATFORM } from "./keys";

/** A web link under a right-click, and where to open its menu. */
export interface PickedLink {
  url: string;
  x: number;
  y: number;
}

// Stops at quotes, brackets that enclose a link, table lines and full-width punctuation, none of which a printed URL holds bare.
const WEB_URL =
  /https?:\/\/[^\s<>"'`{}|\\^\p{Cc}\u2500-\u259f\u3000-\u303f\uff00-\uff65]+/giu;
const TRAILING = /[.,;:!?*_~…]$/u;
const CLOSERS: Readonly<Record<string, string>> = { ")": "(", "]": "[" };
// A wrapped link can fill rows, but a file of one endless line must not be read whole on a click.
const MOST_WRAPPED_ROWS = 50;

/** `url` in the form a browser reads it, so its real host and any hidden characters show; none unless it is http or https. */
export function webAddress(url: string): string | undefined {
  try {
    const parsed = new URL(url);
    return ["http:", "https:"].includes(parsed.protocol)
      ? parsed.href
      : undefined;
  } catch {
    return undefined;
  }
}

function count(text: string, char: string): number {
  return text.split(char).length - 1;
}

// The full stop or bracket after a link belongs to the sentence, unless the link opened that bracket.
function trimmed(url: string): string {
  let kept = url;
  for (;;) {
    const end = kept.slice(-1);
    const opener = CLOSERS[end];
    const spare =
      opener === undefined
        ? TRAILING.test(kept)
        : count(kept, end) > count(kept, opener);
    if (!spare) return kept;
    kept = kept.slice(0, -1);
  }
}

/** The web link that covers the character at `at`, if one does. */
export function urlIn(text: string, at: number): string | undefined {
  for (const found of text.matchAll(WEB_URL)) {
    const url = trimmed(found[0]);
    if (at >= found.index && at < found.index + url.length) {
      return webAddress(url) === undefined ? undefined : url;
    }
  }
  return undefined;
}

/** The web link printed at a cell of the buffer, joined across the rows the terminal wrapped it over. */
function printedUrl(
  term: Terminal,
  col: number,
  row: number,
): string | undefined {
  const buffer = term.buffer.active;
  let first = row;
  while (
    row - first < MOST_WRAPPED_ROWS &&
    buffer.getLine(first)?.isWrapped === true
  )
    first--;
  let text = "";
  let at = -1;
  let cell: IBufferCell | undefined;
  for (let y = first; y - row < MOST_WRAPPED_ROWS; y++) {
    const line = buffer.getLine(y);
    if (!line || (y > row && !line.isWrapped)) break;
    for (let x = 0; x < term.cols; x++) {
      cell = line.getCell(x, cell);
      if (!cell) break;
      if (y === row && x === col) at = text.length;
      // The second half of a wide character holds nothing of its own.
      if (cell.getWidth() > 0) text += cell.getChars() || " ";
    }
  }
  return at < 0 ? undefined : urlIn(text, at);
}

/** Puts a right-click on a web link in the app's hands; one anywhere else stays with xterm and the program. */
export function attachLinks(
  term: Terminal,
  host: HTMLElement,
  picked: (link: PickedLink) => void,
  open: (url: string) => void,
  platform: Platform = PLATFORM,
): () => void {
  // A program's own link (OSC 8) under the pointer, which only this handler is told of.
  let hovered: string | undefined;
  const handler: ILinkHandler = {
    activate: (event, url) => {
      // The right button has the menu.
      if (event.button !== 0) return;
      if (confirm(`Open ${webAddress(url) ?? url}?`)) open(url);
    },
    hover: (_event, url) => {
      hovered = url;
    },
    leave: () => {
      hovered = undefined;
    },
  };
  term.options.linkHandler = handler;

  const linkAt = (event: MouseEvent): string | undefined => {
    const screen = term.element?.querySelector(".xterm-screen");
    const area = screen?.getBoundingClientRect();
    if (!screen || !area || !(area.width > 0 && area.height > 0)) return;
    const col = Math.floor(
      ((event.clientX - area.left) / area.width) * term.cols,
    );
    const height = area.height / term.rows;
    const row = Math.floor((event.clientY - area.top) / height);
    if (col < 0 || col >= term.cols || row < 0 || row >= term.rows) return;
    // xterm looks for a link only as the pointer changes cell, so this moves it off the row and back; no bubbling, or the program would hear of it.
    const move = (clientY: number) =>
      screen.dispatchEvent(
        new MouseEvent("mousemove", { clientX: event.clientX, clientY }),
      );
    move(event.clientY + (row === 0 ? height : -height));
    move(event.clientY);
    if (hovered !== undefined && webAddress(hovered) !== undefined)
      return hovered;
    return printedUrl(term, col, term.buffer.active.viewportY + row);
  };

  let pressed: string | undefined;
  const onDown = (event: MouseEvent) => {
    // Ctrl+click is a Mac's other right-click.
    const right =
      event.button === 2 ||
      (platform === "mac" && event.button === 0 && event.ctrlKey);
    pressed = right ? linkAt(event) : undefined;
    if (pressed === undefined) return;
    event.preventDefault();
    event.stopPropagation();
  };
  const onUp = (event: MouseEvent) => {
    if (pressed !== undefined) event.stopPropagation();
  };
  const onMenu = (event: MouseEvent) => {
    if (pressed === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    picked({ url: pressed, x: event.clientX, y: event.clientY });
  };
  // Capture phase, so neither xterm nor a program that takes the mouse sees a press the menu answers.
  host.addEventListener("mousedown", onDown, true);
  host.addEventListener("mouseup", onUp, true);
  host.addEventListener("contextmenu", onMenu, true);
  return () => {
    host.removeEventListener("mousedown", onDown, true);
    host.removeEventListener("mouseup", onUp, true);
    host.removeEventListener("contextmenu", onMenu, true);
  };
}
