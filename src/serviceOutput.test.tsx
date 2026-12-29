import { afterAll, afterEach, expect, test, vi } from "vitest";

import {
  button,
  cleanup,
  click,
  field,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import { CELL_HEIGHT, CELL_WIDTH, sizeCells } from "./termLayout";

const unsize = sizeCells();
afterAll(unsize);

afterEach(async () => {
  vi.unstubAllGlobals();
  await cleanup();
});

const URL_PRINTED = "https://four-fake-words.z1.trycloudflare.com";

/** The output of a running service that printed `text`, with a clipboard and a browser that only take notes. */
async function output(text: string) {
  const opened: unknown[] = [];
  const clipboard: string[] = [];
  let print: (bytes: ArrayBuffer) => void = () => undefined;
  const row = {
    id: 1,
    name: "tunnel",
    phase: "running",
    url: URL_PRINTED,
    folder: null,
    shell: null,
    startWithApp: false,
    restart: true,
    problem: null,
  };
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: {
      writeText: (copied: string) => {
        clipboard.push(copied);
        return Promise.resolve();
      },
    },
  });
  const root = await renderApp(() => SAVED, {
    ...ptyCore().core,
    services_view: () => ({ folded: false, services: [row] }),
    service_watch: (args) => {
      const channel = field(args, "output") as { onmessage: typeof print };
      print = (bytes) => {
        channel.onmessage(bytes);
      };
      return 7;
    },
    service_unwatch: () => null,
    update_open_link: (args) => {
      opened.push(field(args, "url"));
      return null;
    },
  });
  await settle();
  root.querySelector<HTMLButtonElement>(".service-name")?.click();
  await settle();
  const more = async (text: string) => {
    print(new TextEncoder().encode(text).buffer);
    await new Promise((done) => setTimeout(done, 50));
  };
  await more(text);
  const screen = root.querySelector<HTMLElement>(".xterm-screen");
  if (!screen) throw new Error("no output");
  // xterm takes the padding off a pointer's place, and happy-dom gives none as "".
  screen.style.padding = "0px";
  screen.getBoundingClientRect = () =>
    new DOMRect(0, 0, 80 * CELL_WIDTH, 24 * CELL_HEIGHT);
  const mouse = (type: string, over: MouseEventInit) =>
    screen.dispatchEvent(
      new MouseEvent(type, {
        clientX: 20,
        clientY: 4,
        detail: 1,
        bubbles: true,
        cancelable: true,
        ...over,
      }),
    );
  /** The pointer over a cell, with the left button down or let go. */
  const left = (type: string, col: number, row: number) =>
    mouse(type, {
      button: 0,
      buttons: type === "mouseup" ? 0 : 1,
      clientX: (col + 0.5) * CELL_WIDTH,
      clientY: (row + 0.5) * CELL_HEIGHT,
    });
  return { root, opened, clipboard, mouse, left, more };
}

test("a link in a service's output has a tab's menu, and gives the keyboard back", async () => {
  const { root, opened, clipboard, mouse } = await output(URL_PRINTED);
  const menu = () => root.querySelector('[aria-label="Link menu"]');
  for (const item of ["Copy link", "Open link"]) {
    mouse("mousedown", { button: 2, buttons: 2 });
    mouse("contextmenu", { button: 2, buttons: 2 });
    await settle();
    expect(menu()?.textContent).toContain(`${URL_PRINTED}/`);
    expect(document.activeElement).toBe(button(root, "Copy link"));

    click(root, item);
    await settle();
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(
      root.querySelector(".service-view .xterm-helper-textarea"),
    );
  }
  expect(clipboard).toEqual([URL_PRINTED]);
  expect(opened).toEqual([URL_PRINTED]);
});

test("neither the look for a link nor another button's release moves the rows of a drag", async () => {
  const { clipboard, mouse, left, more } = await output(
    `${LINES.join("")}${URL_PRINTED} |`,
  );
  const end = URL_PRINTED.length;
  const at = (col: number) => ({
    clientX: (col + 0.5) * CELL_WIDTH,
    clientY: 23.5 * CELL_HEIGHT,
  });

  mouse("mousedown", { button: 0, buttons: 1, ctrlKey: true, ...at(0) });
  await more("\r\nnext");
  mouse("mouseup", { button: 2, buttons: 1, ...at(0) });
  await more("\r\nlast");
  left("mousemove", end, 23);
  left("mouseup", end, 23);

  expect(clipboard).toEqual([URL_PRINTED]);
});

test("a click with a key held opens a link in a service's output", async () => {
  const { opened, mouse } = await output(URL_PRINTED);
  for (const key of [{ ctrlKey: true }, { shiftKey: true }]) {
    mouse("mousedown", { button: 0, buttons: 1, ...key });
    mouse("mouseup", { button: 0, ...key });
  }
  await settle();
  expect(opened).toEqual([URL_PRINTED, URL_PRINTED]);
});

const LINES = Array.from({ length: 30 }, (_, n) => `line ${String(n)}\r\n`);

/** Waits until the last row of the output says `text`. */
const drawn = (root: HTMLElement, text: string) =>
  vi.waitFor(() => {
    const rows = [...root.querySelectorAll(".service-view .xterm-rows > div")];
    expect(rows.at(-1)?.textContent.trim()).toBe(text);
  });

test("output that comes while the user selects doesn't move the rows under the pointer", async () => {
  const { root, clipboard, left, more } = await output(
    `${LINES.join("")}${URL_PRINTED} |`,
  );
  const end = URL_PRINTED.length;

  left("mousedown", 0, 23);
  await more("\r\nnext\r\nand next");
  left("mousemove", end, 23);
  await more("\r\nlast");
  left("mouseup", end, 23);
  expect(clipboard).toEqual([URL_PRINTED]);

  // What came meanwhile is there once the button is up.
  await drawn(root, "last");
  left("mousedown", 0, 23);
  left("mousemove", 4, 23);
  left("mouseup", 4, 23);
  expect(clipboard.slice(1)).toEqual(["last"]);
});

test("a button let go outside the window holds nothing back", async () => {
  const { root, clipboard, left, mouse, more } = await output(LINES.join(""));
  left("mousedown", 0, 5);
  await more("late");
  mouse("mousemove", { buttons: 0 });
  await drawn(root, "late");

  left("mousedown", 0, 23);
  left("mousemove", 4, 23);
  left("mouseup", 4, 23);
  expect(clipboard).toEqual(["late"]);
});

test("Ctrl+C copies the selection again and leaves it, and does nothing without one", async () => {
  const { root, clipboard, left } = await output(`${URL_PRINTED} |`);
  const input = root.querySelector(".service-view .xterm-helper-textarea");
  const copy = () => {
    const event = new KeyboardEvent("keydown", {
      key: "c",
      code: "KeyC",
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(event, "keyCode", { value: 67 });
    input?.dispatchEvent(event);
  };
  copy();
  expect(clipboard).toEqual([]);

  left("mousedown", 0, 0);
  left("mousemove", 8, 0);
  left("mouseup", 8, 0);
  copy();
  copy();
  expect(clipboard).toEqual(Array(3).fill("https://"));
});
