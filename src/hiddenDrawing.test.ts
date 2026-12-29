import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { createRenderer } from "./Terminal";
import { sizeCells } from "./termLayout";

let unsize: () => void;
let term: Terminal;
let drawn: number;

beforeEach(() => {
  unsize = sizeCells();
  // happy-dom has no WebGL, so xterm's own renderer draws.
  vi.spyOn(console, "warn").mockImplementation(() => undefined);
  const host = document.body.appendChild(document.createElement("div"));
  term = new Terminal({ cols: 40, rows: 5, allowProposedApi: true });
  term.open(host);
  drawn = 0;
  term.onRender(() => drawn++);
});

afterEach(() => {
  term.dispose();
  document.body.replaceChildren();
  unsize();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const frames = () => new Promise((resolve) => setTimeout(resolve, 60));
const print = (text: string) =>
  new Promise<void>((resolve) => {
    term.write(text, resolve);
  });
const rowText = (row: number) =>
  term.buffer.active.getLine(row)?.translateToString(true);

// happy-dom's IntersectionObserver never reports, so only the call into xterm's internals can pass this; a new xterm without it fails here.
test("a hidden terminal draws nothing, and draws at once when it shows", async () => {
  const renderer = createRenderer(term);
  renderer.show();
  await print("shown\r\n");
  await frames();
  expect(drawn).toBeGreaterThan(0);

  renderer.hide();
  await frames();
  drawn = 0;
  await print("hidden\r\n");
  await frames();
  expect(drawn).toBe(0);
  expect(rowText(1)).toBe("hidden");

  renderer.show();
  await frames();
  expect(drawn).toBeGreaterThan(0);
  expect(term.element?.querySelector(".xterm-rows")?.textContent).toContain(
    "hidden",
  );
});

test("a terminal scrolled up or with a selection keeps both while hidden", async () => {
  const renderer = createRenderer(term);
  renderer.show();
  for (let i = 0; i < 20; i++) await print(`line ${String(i)}\r\n`);
  term.scrollLines(-10);
  const top = term.buffer.active.viewportY;
  term.select(0, top, 6);
  const selected = term.getSelection();

  renderer.hide();
  for (let i = 20; i < 30; i++) await print(`line ${String(i)}\r\n`);
  expect(term.getSelection()).toBe(selected);
  renderer.show();
  await frames();

  expect(selected).toBe(rowText(top)?.slice(0, 6));
  expect(term.getSelection()).toBe(selected);
  expect(term.buffer.active.viewportY).toBe(top);
});

test("without content-visibility a hidden terminal goes on drawing", async () => {
  vi.stubGlobal("CSS", { supports: () => false });
  const renderer = createRenderer(term);
  renderer.show();
  await frames();
  renderer.hide();
  await frames();
  drawn = 0;
  await print("hidden\r\n");
  await frames();
  expect(drawn).toBeGreaterThan(0);
});

test("a call that fails inside xterm stops neither showing nor hiding", () => {
  const { _core: core } = term as Terminal & {
    _core: {
      _renderService: { _handleIntersectionChange: (entry: unknown) => void };
    };
  };
  const told = vi
    .spyOn(core._renderService, "_handleIntersectionChange")
    .mockImplementation(() => {
      throw new Error("changed");
    });
  const renderer = createRenderer(term);
  expect(() => {
    renderer.show();
    renderer.hide();
    renderer.show();
  }).not.toThrow();
  expect(told).toHaveBeenCalledTimes(3);
});
