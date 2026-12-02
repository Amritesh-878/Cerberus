import type { Terminal } from "@xterm/xterm";

import type { TabKind } from "./keys";

/** What the terminal is in when the wheel turns over it. */
export interface WheelView {
  kind: TabKind;
  /** The program asked for mouse reports, so xterm sends the wheel to it as reports. */
  mouseReports: boolean;
  alternate: boolean;
}

/** The part of a wheel event that says how far it turned. */
export interface WheelTurn {
  deltaY: number;
  deltaMode: number;
}

const PAGE_UP = "\x1b[5~";
const PAGE_DOWN = "\x1b[6~";
// Browsers report a mouse notch as 100 px or 3 lines, so each notch is one page key.
const NOTCH_PX = 100;
const LINE_PX = NOTCH_PX / 3;
const DOM_DELTA_LINE = 1;
const DOM_DELTA_PAGE = 2;

function pixels(turn: WheelTurn): number {
  if (turn.deltaMode === DOM_DELTA_LINE) return turn.deltaY * LINE_PX;
  if (turn.deltaMode === DOM_DELTA_PAGE) return turn.deltaY * NOTCH_PX;
  return turn.deltaY;
}

// `null` leaves the turn to xterm; in a Claude tab its arrow-key fallback would step the prompt history, so PgUp/PgDn go instead.
export function createWheel(): (
  view: WheelView,
  turn: WheelTurn,
) => string | null {
  let carry = 0;
  return (view, turn) => {
    if (view.mouseReports || !view.alternate || view.kind !== "claude") {
      carry = 0;
      return null;
    }
    const moved = pixels(turn);
    // A sideways turn moves nothing up or down, so it keeps what has built up.
    if (moved === 0) return "";
    // A turn the other way starts afresh, so the first notch back always scrolls.
    if (Math.sign(moved) !== Math.sign(carry)) carry = 0;
    carry += moved;
    const notches = Math.trunc(carry / NOTCH_PX);
    carry -= notches * NOTCH_PX;
    return (notches < 0 ? PAGE_UP : PAGE_DOWN).repeat(Math.abs(notches));
  };
}

/** `send` goes straight to the program, so the wheel never counts as typing. */
export function attachWheel(
  term: Terminal,
  kind: () => TabKind,
  send: (keys: string) => void,
): void {
  const wheel = createWheel();
  term.attachCustomWheelEventHandler((event) => {
    const keys = wheel(
      {
        kind: kind(),
        mouseReports: term.modes.mouseTrackingMode !== "none",
        alternate: term.buffer.active.type === "alternate",
      },
      event,
    );
    if (keys === null) return true;
    event.preventDefault();
    if (keys) send(keys);
    return false;
  });
}
