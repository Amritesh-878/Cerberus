import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Platform } from "./keys";
import { attachLinks, type PickedLink, urlIn, webAddress } from "./links";
import { CELL_HEIGHT, CELL_WIDTH, layOutScreen, sizeCells } from "./termLayout";

describe("urlIn", () => {
  const at = (text: string, on: string) => urlIn(text, text.indexOf(on));

  it.each([
    ["see https://example.com/a, ok", "https://example.com/a"],
    ["see https://example.com/a.", "https://example.com/a"],
    ["(https://example.com/a)", "https://example.com/a"],
    ["https://example.com/a_(b)", "https://example.com/a_(b)"],
    ["[x](https://example.com/a?b=1#c)", "https://example.com/a?b=1#c"],
    ['"http://localhost:3000/"', "http://localhost:3000/"],
    ["│ https://example.com/a│", "https://example.com/a"],
    ["**https://example.com/a**", "https://example.com/a"],
  ])("finds the link in %s", (text, url) => {
    expect(at(text, "http")).toBe(url);
  });

  it("finds nothing beside a link, or for another kind of address", () => {
    expect(at("see https://example.com/a, ok", ", ok")).toBeUndefined();
    expect(at("see https://example.com/a, ok", "see")).toBeUndefined();
    expect(at("file:///etc/passwd", "file")).toBeUndefined();
    expect(at("javascript:alert(1)", "java")).toBeUndefined();
    expect(at("https://", "http")).toBeUndefined();
  });

  it("picks the link under the pointer out of two", () => {
    const text = "https://a.example https://b.example";
    expect(at(text, "b.example")).toBe("https://b.example");
  });
});

describe("webAddress", () => {
  it("shows the real host and refuses anything but http and https", () => {
    expect(webAddress("https://b\u00fccher.example/")).toBe(
      "https://xn--bcher-kva.example/",
    );
    expect(webAddress("https://example.com/\u202egnp.exe")).not.toContain(
      "\u202e",
    );
    expect(webAddress("file:///C:/x.exe")).toBeUndefined();
    expect(webAddress("javascript:alert(1)")).toBeUndefined();
    expect(webAddress("not a link")).toBeUndefined();
  });
});

describe("a right-click in a terminal", () => {
  const MOUSE = "\x1b[?1000h\x1b[?1006h";
  let unsize: () => void = () => undefined;
  let undo: (() => void)[] = [];
  beforeEach(() => {
    unsize = sizeCells();
  });
  afterEach(() => {
    undo.forEach((end) => {
      end();
    });
    undo = [];
    unsize();
    vi.unstubAllGlobals();
  });

  async function opened(text: string, platform: Platform = "other") {
    const term = new Terminal({ allowProposedApi: true, cols: 40, rows: 10 });
    const host = document.createElement("div");
    document.body.append(host);
    term.open(host);
    const screen = layOutScreen(term);
    const picked: PickedLink[] = [];
    const opens: string[] = [];
    const sent: string[] = [];
    term.onData((data) => sent.push(data));
    const detach = attachLinks(
      term,
      host,
      (link) => picked.push(link),
      (url) => opens.push(url),
      platform,
    );
    undo.push(detach, () => {
      term.dispose();
      host.remove();
    });
    await new Promise<void>((resolve) => {
      term.write(text, resolve);
    });
    const press = (col: number, row: number, over: MouseEventInit = {}) => {
      const init: MouseEventInit = {
        button: 2,
        buttons: 2,
        clientX: (col + 0.5) * CELL_WIDTH,
        clientY: (row + 0.5) * CELL_HEIGHT,
        bubbles: true,
        cancelable: true,
        ...over,
      };
      screen.dispatchEvent(new MouseEvent("mousedown", init));
      const menu = new MouseEvent("contextmenu", init);
      screen.dispatchEvent(menu);
      screen.dispatchEvent(new MouseEvent("mouseup", { ...init, buttons: 0 }));
      return menu.defaultPrevented;
    };
    const leave = () => screen.dispatchEvent(new MouseEvent("mouseleave"));
    return { press, picked, opens, sent, leave };
  }

  it("hands over a printed link, and the program hears nothing of the press", async () => {
    const { press, picked, sent } = await opened(
      `${MOUSE}see https://example.com/a ok`,
    );
    expect(press(6, 0)).toBe(true);
    expect(picked).toEqual([{ url: "https://example.com/a", x: 52, y: 8.5 }]);
    expect(sent).toEqual([]);
  });

  it("leaves a right-click beside a link to the program", async () => {
    const { press, picked, sent } = await opened(
      `${MOUSE}see https://example.com/a ok`,
    );
    expect(press(1, 0)).toBe(false);
    expect(picked).toEqual([]);
    expect(sent).toEqual(["\x1b[<2;2;1M", "\x1b[<2;2;1m"]);
  });

  it("joins a link the terminal wrapped, from either row", async () => {
    const url = `https://example.com/${"x".repeat(60)}`;
    const { press, picked } = await opened(`${url} end`);
    press(3, 0);
    press(3, 1);
    expect(picked.map((link) => link.url)).toEqual([url, url]);
  });

  it("finds the right cell after wide characters", async () => {
    const { press, picked } = await opened("日本 https://example.com/a");
    press(4, 0);
    expect(picked).toEqual([]);
    press(5, 0);
    expect(picked.map((link) => link.url)).toEqual(["https://example.com/a"]);
  });

  it("gives where a program's own link goes, not what it says, twice in the same place", async () => {
    const { press, picked, leave } = await opened(
      "\x1b]8;;https://real.example/x\x1b\\https://shown.example\x1b]8;;\x1b\\",
    );
    press(3, 0);
    // The menu covers the terminal, and the pointer has not moved when it closes.
    leave();
    press(3, 0);
    expect(picked.map((link) => link.url)).toEqual([
      "https://real.example/x",
      "https://real.example/x",
    ]);
  });

  it("offers nothing for a program's link that is not http or https", async () => {
    const { press, picked } = await opened(
      "\x1b]8;;file:///C:/x.exe\x1b\\click here\x1b]8;;\x1b\\",
    );
    expect(press(3, 0)).toBe(false);
    expect(picked).toEqual([]);
  });

  it("takes Ctrl+click as a right-click on a Mac only", async () => {
    const ctrl = { button: 0, buttons: 1, ctrlKey: true };
    const mac = await opened("https://example.com/a", "mac");
    mac.press(3, 0, ctrl);
    expect(mac.picked).toHaveLength(1);
    const other = await opened("https://example.com/a", "other");
    other.press(3, 0, ctrl);
    expect(other.picked).toEqual([]);
  });

  it("opens a program's link on a left click only after a yes that names it", async () => {
    const answers = [false, true];
    const asked: string[] = [];
    vi.stubGlobal("confirm", (text: string) => {
      asked.push(text);
      return answers.shift();
    });
    const { press, opens } = await opened(
      "\x1b]8;;https://real.example/x\x1b\\here\x1b]8;;\x1b\\",
    );
    const left = { button: 0, buttons: 1 };
    // The pointer has to reach the link before the click, as a real one does.
    press(1, 0);
    press(1, 0, left);
    expect(opens).toEqual([]);
    press(1, 0, left);
    expect(opens).toEqual(["https://real.example/x"]);
    expect(asked).toEqual(Array(2).fill("Open https://real.example/x?"));
  });
});
