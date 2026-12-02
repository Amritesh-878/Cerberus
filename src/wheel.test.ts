import { Terminal } from "@xterm/xterm";
import { afterEach, describe, expect, it } from "vitest";

import type { TabKind } from "./keys";
import { PROGRAM_MODES_OFF } from "./programModes";
import { attachWheel, createWheel, type WheelView } from "./wheel";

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
