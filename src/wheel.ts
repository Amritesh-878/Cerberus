import type { Terminal } from "@xterm/xterm";

import { type Platform, PLATFORM, type TabKind } from "./keys";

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

/** How a Mac's pixel turns become whole steps, such as rows or pages. */
export interface StepRule {
  /** The travel of one step, in pixels. */
  size: number;
  /** The most steps one event may make; the rest of its travel is dropped, so nothing scrolls on after it. */
  most: number;
}

const PAGE_UP = "\x1b[5~";
const PAGE_DOWN = "\x1b[6~";
// Browsers report a mouse notch as 100 px or 3 lines, so each notch is one page key.
const NOTCH_PX = 100;
const LINE_PX = NOTCH_PX / 3;
// Covers a 40 px notch; Claude Code speeds up a fast run of reports by itself, so more would send a spin hundreds of rows.
const MOST_ROWS = 3;
// macOS scales a mouse's turns by speed, so one slow notch can be 4 px; a resting finger moves less.
const LEAST_NOTCH_PX = 3;
// Turns further apart than this are separate notches or drags.
const QUIET_MS = 150;
const DOM_DELTA_PIXEL = 0;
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

/** Counts travel into signed steps and keeps the remainder; the first turn after a rest makes a step at once and owes its travel. */
export function createSteps(): (
  moved: number,
  at: number,
  rule: StepRule,
) => number {
  let carry = 0;
  let way = 0;
  let last = -Infinity;
  return (moved, at, { size, most }) => {
    if (moved === 0) return 0;
    const turned = Math.sign(moved) !== way;
    const rested = turned || at - last > QUIET_MS;
    if (turned) carry = 0;
    else if (rested) carry = Math.max(carry, 0);
    way = Math.sign(moved);
    last = at;
    carry += Math.abs(moved);
    let steps = Math.max(Math.floor(carry / size), 0);
    if (steps === 0 && rested && Math.abs(moved) >= LEAST_NOTCH_PX) steps = 1;
    carry -= steps * size;
    return steps === 0 ? 0 : way * Math.min(steps, most);
  };
}

function rowHeight(term: Terminal): number {
  const screen = term.element?.querySelector(".xterm-screen");
  return (screen?.getBoundingClientRect().height ?? 0) / term.rows;
}

/** `send` goes straight to the program, so the wheel never counts as typing. */
export function attachWheel(
  term: Terminal,
  kind: () => TabKind,
  send: (keys: string) => void,
  platform: Platform = PLATFORM,
): void {
  const wheel = createWheel();
  const macSteps = createSteps();
  let replaying = false;
  // xterm makes at most one report of an event and shrinks small steps, so each row goes to it as an event of its own.
  const sendRows = (event: WheelEvent, rows: number) => {
    replaying = true;
    try {
      for (let row = 0; row < Math.abs(rows); row++) {
        term.element?.dispatchEvent(
          new WheelEvent("wheel", {
            deltaY: Math.sign(rows),
            deltaMode: DOM_DELTA_LINE,
            clientX: event.clientX,
            clientY: event.clientY,
            ctrlKey: event.ctrlKey,
            altKey: event.altKey,
            cancelable: true,
          }),
        );
      }
    } finally {
      replaying = false;
    }
  };
  // Whether a Mac's turn was dealt with here; the other systems' notches already make one step each.
  const macTurn = (event: WheelEvent, view: WheelView): boolean => {
    if (event.deltaMode !== DOM_DELTA_PIXEL || event.shiftKey) return false;
    if (view.mouseReports) {
      const size = rowHeight(term);
      if (!(size > 0)) return false;
      const rule = { size, most: MOST_ROWS };
      sendRows(event, macSteps(event.deltaY, event.timeStamp, rule));
      return true;
    }
    if (!view.alternate || view.kind !== "claude") return false;
    // One key is half a screen, so one event never sends more.
    const rule = { size: NOTCH_PX, most: 1 };
    const pages = macSteps(event.deltaY, event.timeStamp, rule);
    if (pages !== 0) send(pages < 0 ? PAGE_UP : PAGE_DOWN);
    return true;
  };
  term.attachCustomWheelEventHandler((event) => {
    if (replaying) return true;
    const view: WheelView = {
      kind: kind(),
      mouseReports: term.modes.mouseTrackingMode !== "none",
      alternate: term.buffer.active.type === "alternate",
    };
    if (platform === "mac" && macTurn(event, view)) {
      event.preventDefault();
      return false;
    }
    const keys = wheel(view, event);
    if (keys === null) return true;
    event.preventDefault();
    if (keys) send(keys);
    return false;
  });
}
