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
} from "./harness";
import type { SavedTab, SavedTree } from "./saved";

afterEach(cleanup);

const ALPHA = String.raw`C:\code\alpha`;

function tab(id: number, title: string): SavedTab {
  return {
    id,
    projectId: 1,
    parentId: null,
    title,
    program: "claude",
    cwd: ALPHA,
    account: 0,
  };
}

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: ALPHA }],
  tabs: [tab(2, "planner"), tab(3, "coder")],
  nextId: 4,
};

const pulls = { kind: "github", repo: "example/alpha", label: "alpha" };

async function app() {
  const pty = ptyCore();
  const root = await renderApp(
    () => ({ ...SAVED, panel: { ...SAVED.panel, open: true } }),
    {
      ...pty.core,
      tree_load: () => ({ tree: TREE, notice: null, ended: [] }),
      services_view: () => ({
        folded: false,
        services: [
          {
            id: 1,
            name: "web",
            phase: "running",
            url: null,
            folder: null,
            shell: null,
            startWithApp: false,
            restart: false,
            problem: null,
          },
        ],
      }),
      panel_changes: () => ({
        kind: "repo",
        name: "alpha",
        root: ALPHA,
        branch: "main",
        commit: null,
        base: "origin/main",
        added: 1,
        removed: 0,
        gh: true,
        pulls,
        vscode: true,
      }),
      panel_written: () => [
        {
          folder: String.raw`C:\code\beta`,
          changes: {
            kind: "repo",
            name: "beta",
            root: String.raw`C:\code\beta`,
            branch: "main",
            commit: null,
            base: "origin/main",
            added: 1,
            removed: 0,
            gh: true,
            pulls: { ...pulls, repo: "example/beta", label: "beta" },
            vscode: true,
          },
        },
      ],
      panel_prs: () => [
        {
          number: 7,
          title: "Seventh",
          state: "draft",
          key: "example/alpha#7",
          updated: "u",
        },
      ],
      panel_connectors: () => ({ servers: [], unreadable: [] }),
      panel_skills: () => [],
    },
  );
  await open(root, "planner");
  return { root, spawned: pty.spawned };
}

type Opened = Awaited<ReturnType<typeof app>>;

const OPEN: Record<string, (at: Opened) => Promise<void> | void> = {
  gear: ({ root }) => {
    click(root, "Settings menu");
  },
  tab: ({ root }) => {
    row(root, "coder").dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
    );
  },
  account: ({ root }) => {
    root.querySelector<HTMLElement>(".account-pill")?.click();
  },
  link: async ({ root, spawned }) => {
    emit(spawned, 0, [...new TextEncoder().encode("https://example.com/a")]);
    await new Promise((resolve) => setTimeout(resolve, 50));
    const screen = root.querySelector<HTMLElement>(".xterm-screen");
    if (!screen) throw new Error("no terminal");
    screen.getBoundingClientRect = () => new DOMRect(0, 0, 640, 240);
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
  },
  service: ({ root }) => {
    click(root, "web menu");
  },
  row: ({ root }) => {
    click(root, "More for beta");
  },
  "pull request": ({ root }) => {
    click(root, "More for #7");
  },
};

const NAMES = Object.keys(OPEN);

async function opened(name: string) {
  const at = await app();
  await OPEN[name]?.(at);
  await settle();
  const menu = at.root.querySelector<HTMLElement>('[role="menu"]');
  if (!menu) throw new Error(`no ${name} menu`);
  const items = [
    ...menu.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)'),
  ];
  return { ...at, menu, items };
}

function press(key: string, shiftKey = false): KeyboardEvent {
  const event = new KeyboardEvent("keydown", {
    key,
    shiftKey,
    bubbles: true,
    cancelable: true,
  });
  document.activeElement?.dispatchEvent(event);
  return event;
}

const shown = (root: HTMLElement) => root.querySelector('[role="menu"]');

describe.each(NAMES)("the %s menu", (name) => {
  test.each([
    ["Tab", false],
    ["Shift+Tab", true],
  ])("closes on %s, which then moves on", async (_keys, back) => {
    const { root, items } = await opened(name);
    expect(items.length).toBeGreaterThan(1);
    expect(document.activeElement).toBe(items[0]);

    const event = press("Tab", back);
    await settle();

    expect(shown(root)).toBeNull();
    // A link's menu gives the terminal its focus back, and Tab must not take it away.
    expect(event.defaultPrevented).toBe(name === "link");
    if (name === "link")
      expect(document.activeElement?.getAttribute("aria-label")).toBe(
        "Terminal input",
      );
  });

  test("walks its lines with the arrows, Home and End", async () => {
    const { root, items } = await opened(name);
    const at = () => items.findIndex((i) => i === document.activeElement);
    const last = items.length - 1;

    expect(press("ArrowDown").defaultPrevented).toBe(true);
    expect(at()).toBe(1);
    press("ArrowUp");
    expect(at()).toBe(0);
    press("ArrowUp");
    expect(at()).toBe(last);
    press("ArrowDown");
    expect(at()).toBe(0);
    press("End");
    expect(at()).toBe(last);
    press("Home");
    expect(at()).toBe(0);
    expect(shown(root)).not.toBeNull();
  });

  test("closes on Escape", async () => {
    const { root } = await opened(name);
    press("Escape");
    await settle();
    expect(shown(root)).toBeNull();
  });
});

test("Tab goes between the answers of a menu's question, and closes it past the last", async () => {
  const { root, menu } = await opened("service");
  click(menu, "Remove…");
  await settle();
  const remove = button(menu, "Remove");
  expect(document.activeElement).toBe(remove);

  expect(press("ArrowDown").defaultPrevented).toBe(false);
  press("Tab");
  expect(shown(root)).not.toBeNull();
  button(menu, "Cancel").focus();
  press("Tab", true);
  expect(shown(root)).not.toBeNull();
  press("Tab");
  await settle();
  expect(shown(root)).toBeNull();
});
