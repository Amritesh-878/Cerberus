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

/** A press that moves further than this is a drag. */
const CLICK_PX = 4;

/** Whether a left press asks for the link under it: Shift, or Ctrl, which on a Mac is Cmd. */
function asksForLink(event: MouseEvent, platform: Platform): boolean {
  const main = platform === "mac" ? event.metaKey : event.ctrlKey;
  const other = platform === "mac" ? event.ctrlKey : event.metaKey;
  return (
    event.button === 0 && !event.altKey && !other && (main || event.shiftKey)
  );
}

/** Puts a right-click on a web link in the app's hands and opens one clicked with a key held; anything else stays with xterm and the program. */
export function attachLinks(
  term: Terminal,
  host: HTMLElement,
  picked: (link: PickedLink) => void,
  open: (url: string) => void,
  platform: Platform = PLATFORM,
): () => void {
  // A program's own link (OSC 8) under the pointer, which only this handler is told of.
  let hovered: string | undefined;
  const askFirst = (url: string) => {
    if (confirm(`Open ${webAddress(url) ?? url}?`)) open(url);
  };
  const handler: ILinkHandler = {
    activate: (event, url) => {
      // The right button has the menu.
      if (event.button === 0) askFirst(url);
    },
    hover: (_event, url) => {
      hovered = url;
    },
    leave: () => {
      hovered = undefined;
    },
  };
  term.options.linkHandler = handler;

  /** The link at the pointer; `own` is one whose text can say something else than where it goes. */
  const linkAt = (
    event: MouseEvent,
  ): { url: string; own: boolean } | undefined => {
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
        // With the buttons as they are, or this would pass for a release.
        new MouseEvent("mousemove", {
          clientX: event.clientX,
          clientY,
          buttons: event.buttons,
        }),
      );
    move(event.clientY + (row === 0 ? height : -height));
    move(event.clientY);
    if (hovered !== undefined)
      return webAddress(hovered) === undefined
        ? undefined
        : { url: hovered, own: true };
    const url = printedUrl(term, col, term.buffer.active.viewportY + row);
    return url === undefined ? undefined : { url, own: false };
  };

  let pressed: string | undefined;
  // A left press with a key held on a link, kept from everyone until it is known to be a click or a drag.
  let kept:
    { event: MouseEvent; link: { url: string; own: boolean } } | undefined;
  let handedOn: MouseEvent | undefined;
  const hold = (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
  };
  /** The drag begins where the press was, as if nobody had kept it. */
  const handOn = ({ event }: { event: MouseEvent }) => {
    kept = undefined;
    handedOn = new MouseEvent("mousedown", {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: event.view,
      detail: event.detail,
      button: event.button,
      buttons: event.buttons,
      clientX: event.clientX,
      clientY: event.clientY,
      screenX: event.screenX,
      screenY: event.screenY,
      ctrlKey: event.ctrlKey,
      shiftKey: event.shiftKey,
      metaKey: event.metaKey,
    });
    (event.target ?? host).dispatchEvent(handedOn);
  };
  const onMove = (event: MouseEvent) => {
    if (!kept) return;
    // Released where this window heard nothing of it.
    if ((event.buttons & 1) === 0) {
      kept = undefined;
      return;
    }
    const { clientX, clientY } = kept.event;
    const far = Math.hypot(event.clientX - clientX, event.clientY - clientY);
    if (far > CLICK_PX) handOn(kept);
    else event.stopPropagation();
  };
  const onDown = (event: MouseEvent) => {
    if (event === handedOn) return;
    kept = undefined;
    if (asksForLink(event, platform)) {
      const link = linkAt(event);
      if (link) {
        kept = { event, link };
        hold(event);
      }
      pressed = undefined;
      return;
    }
    // Ctrl+click is a Mac's other right-click.
    const right =
      event.button === 2 ||
      (platform === "mac" && event.button === 0 && event.ctrlKey);
    pressed = right ? linkAt(event)?.url : undefined;
    if (pressed !== undefined) hold(event);
  };
  // Let go outside the terminal, which is no click on its link.
  const onUpAnywhere = (event: MouseEvent) => {
    if (event.button !== 0) {
      // The left button's own release went unheard.
      if ((event.buttons & 1) === 0) kept = undefined;
      return;
    }
    if (!(event.target instanceof Node && host.contains(event.target)))
      kept = undefined;
  };
  const onUp = (event: MouseEvent) => {
    if (pressed !== undefined) event.stopPropagation();
    if (!kept || event.button !== 0) return;
    const { link } = kept;
    kept = undefined;
    hold(event);
    if (link.own) askFirst(link.url);
    else open(link.url);
  };
  const onMenu = (event: MouseEvent) => {
    if (pressed === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    picked({ url: pressed, x: event.clientX, y: event.clientY });
  };
  // Capture phase, so neither xterm nor a program that takes the mouse sees a press the menu answers.
  host.addEventListener("mousedown", onDown, true);
  // On the window, as a drag can leave the terminal before it is known to be one.
  window.addEventListener("mousemove", onMove, true);
  window.addEventListener("mouseup", onUpAnywhere, true);
  host.addEventListener("mouseup", onUp, true);
  host.addEventListener("contextmenu", onMenu, true);
  return () => {
    host.removeEventListener("mousedown", onDown, true);
    window.removeEventListener("mousemove", onMove, true);
    window.removeEventListener("mouseup", onUpAnywhere, true);
    host.removeEventListener("mouseup", onUp, true);
    host.removeEventListener("contextmenu", onMenu, true);
  };
}
