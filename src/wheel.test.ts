import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import type { Platform, TabKind } from "./keys";
import { PROGRAM_MODES_OFF } from "./programModes";
import { layOutScreen, sizeCells } from "./termLayout";
import { attachWheel, createSteps, createWheel, type WheelView } from "./wheel";

// The modes Claude Code's full-screen view turns on at start, as it printed them through ConPTY.
const FULL_SCREEN_START =
  "\x1b[?1049h\x1b[2J\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h";
const NOTCH = { deltaY: -100, deltaMode: 0 };
const DOWN = { deltaY: 100, deltaMode: 0 };
const PAGE_UP = "\x1b[5~";
const PAGE_DOWN = "\x1b[6~";

function view(over: Partial<WheelView> = {}): WheelView {
  return { kind: "claude", mouseReports: false, alternate: true, ...over };
}

function written(term: Terminal, data: string): Promise<void> {
  return new Promise((resolve) => {
    term.write(data, resolve);
  });
}

const terminals: Terminal[] = [];
afterEach(() => {
  terminals.splice(0).forEach((term) => {
    term.dispose();
  });
});

function terminal(): Terminal {
  const term = new Terminal({ allowProposedApi: true });
  terminals.push(term);
  return term;
}

describe("createWheel", () => {
  it("leaves the wheel to xterm when the program asked for mouse reports", () => {
    expect(createWheel()(view({ mouseReports: true }), NOTCH)).toBeNull();
  });

  it("leaves the normal screen's scrollback to xterm", () => {
    expect(createWheel()(view({ alternate: false }), NOTCH)).toBeNull();
  });

  it("leaves shells, Antigravity CLI and Codex CLI with xterm's own wheel", () => {
    expect(createWheel()(view({ kind: "shell" }), NOTCH)).toBeNull();
    expect(createWheel()(view({ kind: "cli" }), NOTCH)).toBeNull();
  });

  it("pages a Claude tab with no mouse reports, and never sends arrow keys", () => {
    const wheel = createWheel();
    expect(wheel(view(), NOTCH)).toBe(PAGE_UP);
    expect(wheel(view(), DOWN)).toBe(PAGE_DOWN);
    expect(wheel(view(), { deltaY: -6, deltaMode: 1 })).toBe(PAGE_UP.repeat(2));
    expect(wheel(view(), { deltaY: 1, deltaMode: 2 })).toBe(PAGE_DOWN);
  });

  it("adds up a touchpad's small turns into whole pages", () => {
    const wheel = createWheel();
    const keys = Array.from({ length: 10 }, () =>
      wheel(view(), { deltaY: -25, deltaMode: 0 }),
    ).join("");
    expect(keys).toBe(PAGE_UP.repeat(2));
  });

  it("keeps what has built up through a sideways turn", () => {
    const wheel = createWheel();
    expect(wheel(view(), { deltaY: -60, deltaMode: 0 })).toBe("");
    expect(wheel(view(), { deltaY: 0, deltaMode: 0 })).toBe("");
    expect(wheel(view(), { deltaY: -40, deltaMode: 0 })).toBe(PAGE_UP);
  });

  it("starts afresh when the turn changes direction", () => {
    const wheel = createWheel();
    expect(wheel(view(), { deltaY: -90, deltaMode: 0 })).toBe("");
    expect(wheel(view(), DOWN)).toBe(PAGE_DOWN);
  });
});

describe("attachWheel on an open terminal", () => {
  // Everything that would reach the program: xterm's own input and the wheel's keys.
  function opened(kind: TabKind): { term: Terminal; sent: string[] } {
    const term = terminal();
    const host = document.createElement("div");
    document.body.append(host);
    term.open(host);
    const sent: string[] = [];
    term.onData((data) => sent.push(data));
    attachWheel(
      term,
      () => kind,
      (keys) => sent.push(keys),
    );
    return { term, sent };
  }

  function turn(term: Terminal, deltaY: number): void {
    term.element?.dispatchEvent(
      new WheelEvent("wheel", { deltaY, bubbles: true, cancelable: true }),
    );
  }

  it("sends no arrow keys from a Claude tab's alternate screen without mouse reports", async () => {
    const { term, sent } = opened("claude");
    await written(term, "\x1b[?1049h");
    turn(term, -100);
    turn(term, 100);
    expect(sent).toEqual([PAGE_UP, PAGE_DOWN]);
  });

  it("sends the wheel as mouse reports when the program asked for them", async () => {
    const { term, sent } = opened("claude");
    await written(term, FULL_SCREEN_START);
    turn(term, -100);
    expect(sent.join("")).not.toContain("\x1b[A");
    expect(sent.join("")).not.toContain(PAGE_UP);
  });

  it("keeps xterm's arrow keys for a shell's full-screen program", async () => {
    const { term, sent } = opened("shell");
    await written(term, "\x1b[?1049h");
    turn(term, -100);
    expect(sent).toEqual(["\x1b[A"]);
  });

  it("sends nothing to the program from the normal screen", () => {
    const { term, sent } = opened("claude");
    turn(term, -100);
    expect(sent).toEqual([]);
  });
});

describe("createSteps", () => {
  const ROW = { size: 17, most: 3 };

  it("counts travel into rows and keeps the remainder", () => {
    const steps = createSteps();
    expect([40, 40, 40, 40].map((px, i) => steps(px, i * 16, ROW))).toEqual([
      2, 2, 3, 2,
    ]);
  });

  it("moves one row on the first small turn after a rest, and takes its travel off the next", () => {
    const steps = createSteps();
    expect(steps(4, 0, ROW)).toBe(1);
    // 4 + 29 px is under two rows, and one was sent.
    expect(steps(13, 16, ROW)).toBe(0);
    expect(steps(16, 32, ROW)).toBe(0);
    expect(steps(1, 48, ROW)).toBe(1);
    expect(steps(4, 1000, ROW)).toBe(1);
  });

  it("moves nothing for a finger that only rests on the trackpad", () => {
    const steps = createSteps();
    expect([1, 1, 1].map((px, i) => steps(px, i * 1000, ROW))).toEqual([
      0, 0, 0,
    ]);
  });

  it("caps one event and drops the rest of its travel", () => {
    const steps = createSteps();
    expect(steps(-3000, 0, ROW)).toBe(-3);
    expect(steps(-1, 16, ROW)).toBe(0);
  });

  it("starts afresh when the turn changes direction", () => {
    const steps = createSteps();
    expect(steps(30, 0, ROW)).toBe(1);
    expect(steps(-4, 16, ROW)).toBe(-1);
  });
});

describe("a stream of wheel events on an open terminal", () => {
  let unsize: () => void = () => undefined;
  beforeEach(() => {
    unsize = sizeCells();
  });
  afterEach(() => {
    unsize();
  });

  const MOUSE = "\x1b[?1000h\x1b[?1006h";
  // happy-dom's wheel events have no pointer place, so only a report's button is read.
  const UP = "\x1b[<64";
  const DOWN_REPORT = "\x1b[<65";

  /** Everything the program would get from turns `gap` ms apart. */
  async function sentBy(
    platform: Platform,
    kind: TabKind,
    modes: string,
    turns: readonly number[],
    gap = 16,
  ): Promise<string[]> {
    const term = terminal();
    const host = document.createElement("div");
    document.body.append(host);
    term.open(host);
    const screen = layOutScreen(term);
    const sent: string[] = [];
    term.onData((data) => sent.push(data.split(";", 1)[0] ?? data));
    attachWheel(
      term,
      () => kind,
      (keys) => sent.push(keys),
      platform,
    );
    await written(term, modes);
    turns.forEach((deltaY, i) => {
      const event = new WheelEvent("wheel", {
        deltaY,
        bubbles: true,
        cancelable: true,
      });
      Object.defineProperty(event, "timeStamp", { value: 1000 + i * gap });
      screen.dispatchEvent(event);
    });
    return sent;
  }
  const times = (n: number, px: number) => Array.from({ length: n }, () => px);

  it.each<[string, number[], number, number]>([
    // name, pixels per event, ms between events, reports
    ["ten 40 px notches", times(10, -40), 60, 23],
    ["one 4 px notch", [-4], 0, 1],
    ["five slow 4 px notches", times(5, -4), 300, 5],
    [
      "a fast spin",
      [-8, -40, -90, -160, -240, -240, -200, -120, -60, -20],
      16,
      24,
    ],
    ["a trackpad drag, thirty 6 px steps", times(30, -6), 16, 10],
    ["one 3000 px event", [-3000], 0, 3],
  ])("on a Mac, %s", async (_name, turns, gap, reports) => {
    const sent = await sentBy("mac", "claude", FULL_SCREEN_START, turns, gap);
    expect(sent).toEqual(times(reports, 0).map(() => UP));
  });

  it("on a Mac, turning down reports down", async () => {
    const sent = await sentBy("mac", "cli", MOUSE, times(10, 40), 60);
    expect(sent).toEqual(times(23, 0).map(() => DOWN_REPORT));
  });

  it.each<[Platform, string, number[], number]>([
    ["other", "three 100 px notches", times(3, -100), 3],
    ["linux", "three 120 px notches", times(3, -120), 3],
    ["other", "three notches at 150% scale", times(3, -66.67), 3],
    ["other", "one 3000 px event", [-3000], 1],
  ])("on %s, %s send one report each", async (platform, _n, turns, reports) => {
    const sent = await sentBy(platform, "claude", FULL_SCREEN_START, turns);
    expect(sent).toEqual(times(reports, 0).map(() => UP));
  });

  it("pages a Mac's Claude tab with no mouse reports once per event at most, never with arrows", async () => {
    const alternate = "\x1b[?1049h";
    expect(await sentBy("mac", "claude", alternate, [-4])).toEqual([PAGE_UP]);
    expect(await sentBy("mac", "claude", alternate, [3000])).toEqual([
      PAGE_DOWN,
    ]);
    expect(
      await sentBy("mac", "claude", alternate, times(10, -40), 60),
    ).toEqual(times(4, 0).map(() => PAGE_UP));
  });

  it("sends nothing from a Mac's normal screen", async () => {
    expect(await sentBy("mac", "claude", "", times(10, -40))).toEqual([]);
  });
});

describe("PROGRAM_MODES_OFF", () => {
  it("brings a killed full-screen program's pane back to the normal screen with no mouse reports", async () => {
    const term = terminal();
    await written(term, FULL_SCREEN_START);
    expect(term.buffer.active.type).toBe("alternate");
    expect(term.modes.mouseTrackingMode).toBe("any");

    await written(term, PROGRAM_MODES_OFF);

    expect(term.buffer.active.type).toBe("normal");
    expect(term.modes.mouseTrackingMode).toBe("none");
    expect(term.modes.applicationCursorKeysMode).toBe(false);
  });

  it("lets a program that draws inline, started after one, keep its scrollback", async () => {
    const term = terminal();
    await written(term, FULL_SCREEN_START);
    await written(term, PROGRAM_MODES_OFF);
    await written(term, "chat line\r\n".repeat(60));

    expect(term.buffer.active.type).toBe("normal");
    expect(term.buffer.active.length).toBeGreaterThan(term.rows);
  });

  it("puts the cursor back where it was before the full-screen program", async () => {
    const term = terminal();
    await written(term, "one\r\ntwo\r\nthree");
    const before = [term.buffer.active.cursorX, term.buffer.active.cursorY];
    await written(term, `${FULL_SCREEN_START}\x1b[20;5H`);

    await written(term, PROGRAM_MODES_OFF);

    expect([term.buffer.active.cursorX, term.buffer.active.cursorY]).toEqual(
      before,
    );
  });

  it("leaves the cursor of a program that drew inline where it is", async () => {
    const term = terminal();
    // A position saved long ago, which a bare `?1049l` would jump back to.
    await written(term, "\x1b7one\r\ntwo\r\nthree");
    const before = [term.buffer.active.cursorX, term.buffer.active.cursorY];

    await written(term, PROGRAM_MODES_OFF);

    expect([term.buffer.active.cursorX, term.buffer.active.cursorY]).toEqual(
      before,
    );
  });

  it("keeps the modes a full-screen program sets again after it", async () => {
    const term = terminal();
    await written(term, FULL_SCREEN_START);
    await written(term, PROGRAM_MODES_OFF);
    await written(term, FULL_SCREEN_START);

    expect(term.buffer.active.type).toBe("alternate");
    expect(term.modes.mouseTrackingMode).toBe("any");
  });
});
