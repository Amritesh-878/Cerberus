import { Terminal } from "@xterm/xterm";
import { afterEach, describe, expect, test } from "vitest";

import {
  button,
  cleanup,
  click,
  emit,
  open,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
  openSettings,
} from "./harness";
import { CLAUDE_COPY, type TabKind } from "./keys";
import type { SavedTree } from "./saved";
import { runAction } from "./Terminal";
import { goesToTerminal, typesText } from "./typingFocus";

afterEach(cleanup);

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\p1` }],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: null,
      account: 0,
    },
  ],
  nextId: 7,
};

async function app(extra: Record<string, (args: unknown) => unknown> = {}) {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    tree_load: () => ({ tree: TREE, notice: null }),
    ...extra,
  });
  await open(root, "planner");
  return { root, pty };
}

const terminalInput = (root: HTMLElement) =>
  root.querySelector(".tab-view.shown .xterm-helper-textarea");

/** A key pressed where the focus is, as a real one arrives. */
function type(key: string, mods: KeyboardEventInit = {}): KeyboardEvent {
  const event = new KeyboardEvent("keydown", {
    key,
    bubbles: true,
    cancelable: true,
    ...mods,
  });
  (document.activeElement ?? document.body).dispatchEvent(event);
  return event;
}

function unfocus(): void {
  if (document.activeElement instanceof HTMLElement)
    document.activeElement.blur();
  expect(document.activeElement).toBe(document.body);
}

describe("typesText", () => {
  const key = (name: string, mods: Partial<KeyboardEventInit> = {}) =>
    typesText(new KeyboardEvent("keydown", { key: name, ...mods }));

  test.each(["a", "A", "7", "?", " ", "é", "Ж", "Dead", "Process"])(
    "%s types",
    (name) => {
      expect(key(name)).toBe(true);
    },
  );

  test.each([
    "Enter",
    "Tab",
    "Escape",
    "ArrowDown",
    "F2",
    "Shift",
    "Backspace",
  ])("%s does not", (name) => {
    expect(key(name)).toBe(false);
  });

  test("a shortcut does not type, but AltGr does", () => {
    expect(key("c", { ctrlKey: true })).toBe(false);
    expect(key("c", { metaKey: true })).toBe(false);
    // happy-dom reads any Alt as AltGr, so the state is given here.
    const alt = { altKey: true, shiftKey: false, metaKey: false };
    const plain = { ...alt, ctrlKey: false, getModifierState: () => false };
    const altGr = { ...alt, ctrlKey: true, getModifierState: () => true };
    expect(typesText({ ...plain, key: "b" })).toBe(false);
    expect(typesText({ ...altGr, key: "@" })).toBe(true);
  });
});

describe("goesToTerminal", () => {
  const key = new KeyboardEvent("keydown", { key: "a" });
  const page = (html: string) => {
    const made = document.implementation.createHTMLDocument();
    made.body.innerHTML = html;
    return made;
  };

  test.each([
    '<div role="alertdialog">Discard?</div>',
    '<div role="dialog">Send?</div>',
    '<div role="menu"></div>',
  ])("a layer the window is not told of keeps the key: %s", (html) => {
    expect(goesToTerminal(key, null, page(""))).toBe(true);
    expect(goesToTerminal(key, null, page(html))).toBe(false);
  });

  test.each([
    ["<input>", false],
    ["<textarea></textarea>", false],
    ['<div contenteditable="true"></div>', false],
    ["<select></select>", false],
    ["<button></button>", true],
    ['<input type="checkbox">', true],
    ['<div class="service-terminal"><textarea></textarea></div>', true],
  ])("with the focus on %s it is %s", (html, goes) => {
    const made = page(html);
    const focused = made.querySelector("textarea") ?? made.body.children[0];
    expect(goesToTerminal(key, focused ?? null, made)).toBe(goes);
  });
});

test("the terminal empties its hidden field at a key, or xterm would send that text again", async () => {
  const { root } = await app();
  const input = terminalInput(root);
  if (!(input instanceof HTMLTextAreaElement)) throw new Error("no field");
  input.focus();
  input.value = "HI ";
  type("Shift");
  expect(input.value).toBe("");
});

describe("typing with the focus outside the terminal", () => {
  test("moves the focus to the shown terminal and leaves the key to the browser", async () => {
    const { root } = await app();
    unfocus();
    const event = type("a");
    expect(document.activeElement).toBe(terminalInput(root));
    // Cancelled here, the key would be typed nowhere.
    expect(event.defaultPrevented).toBe(false);
  });

  test("a focused sidebar row gives letters up and keeps Space, Enter and the arrows", async () => {
    const { root } = await app();
    const select = row(root, "planner").querySelector<HTMLElement>(
      ".tab-select",
    );
    for (const key of [" ", "Enter", "ArrowDown"]) {
      select?.focus();
      type(key);
      expect(document.activeElement).toBe(select);
    }
    type("a");
    expect(document.activeElement).toBe(terminalInput(root));
  });

  test("shortcuts, Enter and arrows on the bare page move nothing", async () => {
    await app();
    unfocus();
    type("Enter");
    type("ArrowDown");
    type("l", { ctrlKey: true });
    type("c", { metaKey: true });
    expect(document.activeElement).toBe(document.body);
  });

  test("the search dialog keeps the keyboard, in its box and out of it", async () => {
    const { root } = await app();
    type("F", { ctrlKey: true, shiftKey: true });
    await settle();
    expect(root.querySelector('[role="dialog"]')).not.toBeNull();
    const box = document.activeElement;
    type("a");
    expect(document.activeElement).toBe(box);
    unfocus();
    type("a");
    expect(document.activeElement).toBe(document.body);
  });

  test("an open menu keeps the keyboard", async () => {
    const { root } = await app();
    row(root, "planner").dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
    );
    await settle();
    const menu = root.querySelector('[role="menu"]');
    expect(menu).not.toBeNull();
    type("a");
    expect(document.activeElement).not.toBe(terminalInput(root));
  });

  test("a rename field keeps its letters", async () => {
    const { root } = await app();
    row(root, "planner").querySelector<HTMLElement>(".tab-select")?.focus();
    type("F2");
    await settle();
    const field = document.activeElement;
    expect(field).toBeInstanceOf(HTMLInputElement);
    type("a");
    expect(document.activeElement).toBe(field);
  });

  test("nothing happens on a page with no terminal", async () => {
    const { root } = await app();
    openSettings(root);
    await settle();
    unfocus();
    type("a");
    expect(document.activeElement).toBe(document.body);
  });
});

describe("Cmd+C in a terminal", () => {
  const FULL_SCREEN = "\x1b[?1049h\x1b[?1000h\x1b[?1006h";

  async function copied(kind: TabKind, text: string, select = false) {
    const term = new Terminal({ allowProposedApi: true });
    const typed: string[] = [];
    const sent: string[] = [];
    const clipboard: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: (value: string) => {
          clipboard.push(value);
          return Promise.resolve();
        },
      },
    });
    const host = document.createElement("div");
    document.body.append(host);
    term.open(host);
    term.onData((data) => typed.push(data));
    await new Promise<void>((resolve) => {
      term.write(text, resolve);
    });
    if (select) term.select(0, 0, 5);
    runAction(term, { kind: "copy" }, kind, (keys) => sent.push(keys));
    term.dispose();
    return { typed, sent, clipboard };
  }

  test("copies the terminal's own selection and sends nothing", async () => {
    expect(await copied("shell", "hello world", true)).toEqual({
      typed: [],
      sent: [],
      clipboard: ["hello"],
    });
  });

  test("asks full-screen Claude Code to copy its own, never with Ctrl+C", async () => {
    const { typed, sent, clipboard } = await copied("claude", FULL_SCREEN);
    expect(sent).toEqual([CLAUDE_COPY]);
    expect(CLAUDE_COPY).toBe("\x1b[99;9u");
    expect(typed).toEqual([]);
    expect(clipboard).toEqual([]);
  });

  test.each<[string, TabKind, string]>([
    ["Claude Code outside full screen", "claude", "hello"],
    ["Claude Code with its mouse support off", "claude", "\x1b[?1049h"],
    ["a shell's full-screen program", "shell", FULL_SCREEN],
    ["Antigravity CLI or Codex CLI", "cli", FULL_SCREEN],
  ])("with nothing selected, sends nothing to %s", async (_n, kind, text) => {
    expect(await copied(kind, text)).toEqual({
      typed: [],
      sent: [],
      clipboard: [],
    });
  });
});

describe("the link menu", () => {
  test("shows where the link goes, and copies or opens it, then gives the keyboard back", async () => {
    const calls: unknown[] = [];
    const clipboard: string[] = [];
    const { root, pty } = await app({
      update_open_link: (args) => {
        calls.push(args);
        return null;
      },
    });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: (text: string) => {
          clipboard.push(text);
          return Promise.resolve();
        },
      },
    });
    emit(pty.spawned, 0, [
      ...new TextEncoder().encode("https://example.com/a"),
    ]);
    await new Promise((resolve) => setTimeout(resolve, 50));
    const screen = root.querySelector<HTMLElement>(".xterm-screen");
    if (!screen) throw new Error("no terminal");
    screen.getBoundingClientRect = () => new DOMRect(0, 0, 640, 240);
    const pick = async (item: string) => {
      for (const type of ["mousedown", "contextmenu"])
        screen.dispatchEvent(
          new MouseEvent(type, {
            button: 2,
            clientX: 20,
            clientY: 4,
            bubbles: true,
            cancelable: true,
          }),
        );
      await settle();
      const menu = root.querySelector('[aria-label="Link menu"]');
      expect(menu?.textContent).toContain("https://example.com/a");
      expect(document.activeElement).toBe(button(root, "Copy link"));
      click(root, item);
      await settle();
      expect(root.querySelector('[aria-label="Link menu"]')).toBeNull();
      expect(document.activeElement).toBe(terminalInput(root));
    };

    await pick("Copy link");
    expect(clipboard).toEqual(["https://example.com/a"]);
    expect(calls).toEqual([]);
    await pick("Open link");
    expect(calls).toEqual([{ url: "https://example.com/a" }]);
  });
});
