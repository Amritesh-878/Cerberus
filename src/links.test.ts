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
    /** What the program heard of buttons; moves aside. */
    const pressed = () => sent.filter((data) => !data.startsWith("\x1b[<35"));
    return { press, picked, opens, sent, leave, term, screen, pressed };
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

  describe("with a key held", () => {
    const LINK = "see https://example.com/a ok";
    interface Way {
      platform?: Platform;
      from?: number;
      to?: number;
    }
    /** A left press on `from` with a key held, moved over `to` and released there. */
    async function clicked(
      text: string,
      over: MouseEventInit,
      { platform, from = 6, to }: Way = {},
    ) {
      const open = await opened(text, platform);
      const end = to ?? from;
      const at = (col: number): MouseEventInit => ({
        button: 0,
        buttons: 1,
        detail: 1,
        clientX: (col + 0.5) * CELL_WIDTH,
        clientY: 0.5 * CELL_HEIGHT,
        bubbles: true,
        cancelable: true,
        ...over,
      });
      open.screen.dispatchEvent(new MouseEvent("mousedown", at(from)));
      if (end !== from) {
        const step = Math.sign(end - from);
        for (let col = from + step; col !== end + step; col += step)
          open.screen.dispatchEvent(new MouseEvent("mousemove", at(col)));
      }
      open.screen.dispatchEvent(
        new MouseEvent("mouseup", { ...at(end), buttons: 0 }),
      );
      return open;
    }

    it("opens the link on Ctrl+click and Shift+click, and on Cmd+click on a Mac", async () => {
      const url = ["https://example.com/a"];
      expect((await clicked(LINK, { ctrlKey: true })).opens).toEqual(url);
      expect((await clicked(LINK, { shiftKey: true })).opens).toEqual(url);
      const mac: Way = { platform: "mac" };
      expect((await clicked(LINK, { metaKey: true }, mac)).opens).toEqual(url);
      expect((await clicked(LINK, { shiftKey: true }, mac)).opens).toEqual(url);
      expect((await clicked(LINK, { ctrlKey: true }, mac)).opens).toEqual([]);
      expect((await clicked(LINK, { metaKey: true })).opens).toEqual([]);
      expect((await clicked(LINK, {})).opens).toEqual([]);
    });

    it("a program that takes the mouse hears nothing of it, but of one beside a link", async () => {
      for (const [over, platform] of [
        [{ ctrlKey: true }, "other"],
        [{ shiftKey: true }, "other"],
        [{ metaKey: true }, "mac"],
        [{ shiftKey: true }, "mac"],
      ] as [MouseEventInit, Platform][]) {
        const on = await clicked(MOUSE + LINK, over, { platform });
        expect(on.opens).toHaveLength(1);
        expect(on.pressed()).toEqual([]);
      }
      const beside = await clicked(
        MOUSE + LINK,
        { ctrlKey: true },
        { from: 1 },
      );
      expect(beside.opens).toEqual([]);
      expect(beside.pressed()).toHaveLength(2);
    });

    it("a drag selects as it would have, also inside one link", async () => {
      // Without a program that takes the mouse, xterm itself starts no selection with Shift.
      for (const [text, over] of [
        [MOUSE + LINK, { shiftKey: true }],
        [LINK, { ctrlKey: true }],
      ] as [string, MouseEventInit][]) {
        for (const [to, selected] of [
          [2, "e ht"],
          [12, "tps://"],
        ] as [number, string][]) {
          const { opens, term, pressed } = await clicked(text, over, { to });
          expect(opens).toEqual([]);
          expect(term.getSelection()).toBe(selected);
          expect(pressed()).toEqual([]);
        }
      }
    });

    it("a drag that ends outside the terminal still selects, and one let go there opens nothing", async () => {
      const outside = document.createElement("div");
      document.body.append(outside);
      undo.push(() => {
        outside.remove();
      });
      const { screen, opens, term } = await opened(LINK);
      const at = (col: number, buttons: number): MouseEventInit => ({
        button: 0,
        buttons,
        detail: 1,
        clientX: (col + 0.5) * CELL_WIDTH,
        clientY: 0.5 * CELL_HEIGHT,
        bubbles: true,
        cancelable: true,
        ctrlKey: true,
      });
      screen.dispatchEvent(new MouseEvent("mousedown", at(6, 1)));
      outside.dispatchEvent(new MouseEvent("mousemove", at(12, 1)));
      outside.dispatchEvent(new MouseEvent("mouseup", at(12, 0)));
      expect(term.getSelection()).toBe("tps://");

      // Another button let go out there says nothing about the one that is held.
      term.clearSelection();
      screen.dispatchEvent(new MouseEvent("mousedown", at(6, 1)));
      outside.dispatchEvent(
        new MouseEvent("mouseup", { ...at(6, 1), button: 2 }),
      );
      screen.dispatchEvent(new MouseEvent("mousemove", at(12, 1)));
      screen.dispatchEvent(new MouseEvent("mouseup", at(12, 0)));
      expect(term.getSelection()).toBe("tps://");

      screen.dispatchEvent(new MouseEvent("mousedown", at(6, 1)));
      outside.dispatchEvent(new MouseEvent("mouseup", at(6, 0)));
      screen.dispatchEvent(new MouseEvent("mouseup", at(6, 0)));
      expect(opens).toEqual([]);
    });

    it("asks before a program's own link, by its real address", async () => {
      const asked: string[] = [];
      vi.stubGlobal("confirm", (text: string) => {
        asked.push(text);
        return asked.length > 1;
      });
      const own =
        "\x1b]8;;https://real.example/x\x1b\\https://shown.example\x1b]8;;\x1b\\";
      expect((await clicked(own, { ctrlKey: true })).opens).toEqual([]);
      expect((await clicked(own, { shiftKey: true })).opens).toEqual([
        "https://real.example/x",
      ]);
      expect(asked).toEqual(Array(2).fill("Open https://real.example/x?"));
    });

    it("opens nothing that is not http or https", async () => {
      for (const text of [
        "\x1b]8;;file:///C:/x.exe\x1b\\see this file here\x1b]8;;\x1b\\",
        "a file:///C:/x.exe b",
      ]) {
        expect((await clicked(text, { ctrlKey: true })).opens).toEqual([]);
      }
    });
  });
});
