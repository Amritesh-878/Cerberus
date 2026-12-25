import { afterEach, beforeEach, expect, test, vi } from "vitest";

import {
  activeTitle,
  button,
  cleanup,
  field,
  open,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
  sidebarTitles,
} from "./harness";
import type { SavedTab, SavedTree } from "./saved";

function saved(
  id: number,
  projectId: number,
  program: string,
  title: string,
  parentId: number | null = null,
): SavedTab {
  return {
    id,
    projectId,
    parentId,
    title,
    program,
    cwd: String.raw`C:\code\p${String(projectId)}`,
    account: 1,
  };
}

const TREE: SavedTree = {
  projects: [
    { id: 1, name: "alpha", folder: String.raw`C:\code\p1` },
    { id: 2, name: "beta", folder: String.raw`C:\code\p2` },
  ],
  tabs: [
    saved(3, 1, "claude", "planner"),
    saved(4, 1, "claude", "coder", 3),
    saved(5, 1, "powershell", "shell"),
    saved(6, 2, "claude", "site"),
    saved(7, 2, "powershell", "server"),
  ],
  nextId: 8,
};

const ROW = 30;
const SIDEBAR = new DOMRect(0, 0, 200, 800);
const STAGE = new DOMRect(200, 0, 800, 800);

/** happy-dom has no layout: the sidebar is x 0..200, the chat 200..1000, and each header and row in the list 30 px tall, in order. */
function layOut(this: HTMLElement): DOMRect {
  if (this.matches(".sidebar, .tree")) return SIDEBAR;
  if (this.matches(".stage")) return STAGE;
  const list = this.closest(".tree");
  if (!list) return new DOMRect();
  const lines = [
    ...list.querySelectorAll<HTMLElement>("section > .project, .tab-row"),
  ];
  const mine = this.matches("section")
    ? lines.filter((line) => this.contains(line))
    : lines.filter((line) => line === this);
  const first = mine[0];
  if (!first) return new DOMRect();
  return new DOMRect(0, lines.indexOf(first) * ROW, 200, mine.length * ROW);
}

const realWidth = window.innerWidth;
beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(
    layOut,
  );
});
afterEach(async () => {
  vi.restoreAllMocks();
  Object.defineProperty(window, "innerWidth", {
    value: realWidth,
    configurable: true,
  });
  await cleanup();
});

function restoring(tree: SavedTree = TREE) {
  const pty = ptyCore();
  const saves: SavedTree[] = [];
  return {
    pty,
    saves,
    core: {
      ...pty.core,
      tree_load: () => ({ tree, notice: null }),
      tree_save: (args: unknown) => {
        saves.push(field(args, "tree") as SavedTree);
      },
    },
  };
}

function projectNames(root: HTMLElement): string[] {
  return [...root.querySelectorAll(".project-name span")].map(
    (p) => p.textContent,
  );
}

function header(root: HTMLElement, name: string): HTMLElement {
  const found = [...root.querySelectorAll<HTMLElement>(".project-name")].find(
    (h) => h.textContent === name,
  );
  if (!found) throw new Error(`no ${name} header`);
  return found;
}

function handleOf(root: HTMLElement, title: string): HTMLElement {
  const handle = row(root, title).querySelector<HTMLElement>(".tab-select");
  if (!handle) throw new Error("no handle");
  return handle;
}

/** Presses `handle`, moves to (x, y) and runs `midway` there, then lets go and clicks, as a real release does. */
async function drag(
  handle: HTMLElement,
  x: number,
  y: number,
  midway: () => void = () => undefined,
): Promise<void> {
  handle.setPointerCapture = () => undefined;
  handle.hasPointerCapture = () => false;
  const at = (type: string, clientX: number, clientY: number) => {
    handle.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        clientX,
        clientY,
        button: 0,
        buttons: type === "pointerup" ? 0 : 1,
      }),
    );
  };
  const box = handle.closest(".tab-row, .project")?.getBoundingClientRect();
  const start = (box?.top ?? 0) + ROW / 2;
  at("pointerdown", 40, start);
  at("pointermove", 40, start + 8);
  at("pointermove", x, y);
  await settle();
  midway();
  at("pointerup", x, y);
  handle.click();
  await settle();
}

const ids = (tree: SavedTree | undefined) =>
  tree?.tabs.map((t) => [t.id, t.projectId, t.parentId]);

// Rows: alpha 0-30, planner 30-60, coder 60-90, shell 90-120, beta 120-150, site 150-180, server 180-210.

test("a tab dropped on a row's upper half goes in front of it, with a line there meanwhile, and the order is saved", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);

  await drag(handleOf(root, "shell"), 100, 35, () => {
    expect(row(root, "planner").classList.contains("drop-before")).toBe(true);
    expect(row(root, "shell").classList.contains("dragging")).toBe(true);
    // Over the sidebar the chat area offers no split.
    expect(root.querySelector(".split-drop")).toBeNull();
  });

  expect(sidebarTitles(root)).toEqual([
    "shell",
    "planner",
    "  coder",
    "site",
    "server",
  ]);
  expect(root.querySelector(".drop-before, .dragging, .drag-ghost")).toBeNull();
  expect(ids(restore.saves.at(-1))?.slice(0, 3)).toEqual([
    [5, 1, null],
    [3, 1, null],
    [4, 1, 3],
  ]);
  // The click that ends the drag doesn't select the tab.
  expect(activeTitle(root)).toBeUndefined();
});

test("a tab dropped on a planner's lower half becomes its sub-tab, and back out in front of another", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);

  await drag(handleOf(root, "shell"), 100, 50, () => {
    expect(row(root, "planner").classList.contains("drop-into")).toBe(true);
  });
  expect(sidebarTitles(root)).toEqual([
    "planner",
    "  coder",
    "  shell",
    "site",
    "server",
  ]);

  await drag(handleOf(root, "coder"), 100, 35);
  expect(sidebarTitles(root)).toEqual([
    "coder",
    "planner",
    "  shell",
    "site",
    "server",
  ]);
  expect(restore.saves.at(-1)?.tabs.find((t) => t.id === 4)?.parentId).toBe(
    null,
  );
});

test("an Antigravity tab takes a dropped tab as its sub-tab, a Codex one doesn't, and Alt+Up moves among its sub-tabs", async () => {
  const on = (program: string): SavedTree => ({
    ...TREE,
    tabs: TREE.tabs.map((t) =>
      t.id === 3 ? { ...t, program, account: null } : t,
    ),
  });
  const restore = restoring(on("agy"));
  const root = await renderApp(() => SAVED, restore.core);
  await drag(handleOf(root, "shell"), 100, 50, () => {
    expect(row(root, "planner").classList.contains("drop-into")).toBe(true);
  });
  expect(sidebarTitles(root).slice(0, 3)).toEqual([
    "planner",
    "  coder",
    "  shell",
  ]);
  key(handleOf(root, "shell"), "ArrowUp");
  await settle();
  expect(sidebarTitles(root).slice(0, 3)).toEqual([
    "planner",
    "  shell",
    "  coder",
  ]);
  const saved = restore.saves.at(-1);
  await cleanup();

  const again = await renderApp(() => SAVED, restoring(saved).core);
  expect(sidebarTitles(again).slice(0, 3)).toEqual([
    "planner",
    "  shell",
    "  coder",
  ]);
  await cleanup();

  const codex = await renderApp(() => SAVED, restoring(on("codex")).core);
  await drag(handleOf(codex, "shell"), 100, 50, () => {
    expect(row(codex, "planner").classList.contains("drop-into")).toBe(false);
  });
});

test("a project dragged by its header moves with its tabs, unfolded, and the rail follows", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);

  await drag(header(root, "beta"), 100, 5, () => {
    expect(
      root
        .querySelector('section[data-project="1"]')
        ?.classList.contains("drop-before"),
    ).toBe(true);
  });

  expect(projectNames(root)).toEqual(["beta", "alpha"]);
  expect(sidebarTitles(root)).toEqual([
    "site",
    "server",
    "planner",
    "  coder",
    "shell",
  ]);
  expect(header(root, "beta").getAttribute("aria-expanded")).toBe("true");
  expect(restore.saves.at(-1)?.projects.map((p) => p.id)).toEqual([2, 1]);

  // A narrow window folds the sidebar to the rail.
  Object.defineProperty(window, "innerWidth", {
    value: 800,
    configurable: true,
  });
  window.dispatchEvent(new Event("resize"));
  await settle();
  expect(
    [...root.querySelectorAll(".rail-project")].map((b) =>
      b.getAttribute("aria-label"),
    ),
  ).toEqual(["beta", "alpha"]);
});

test("a tab dropped on another project's header asks first, and on Move goes to its end keeping its folder", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);

  await drag(handleOf(root, "shell"), 100, 135, () => {
    expect(
      header(root, "beta").closest(".project")?.classList.contains("drop-into"),
    ).toBe(true);
  });
  expect(root.querySelector(".confirm")?.textContent).toContain(
    "Move shell to beta? It still runs in p1.",
  );
  expect(restore.saves).toEqual([]);

  button(root, "Move").click();
  await settle();

  expect(root.querySelector(".confirm")).toBeNull();
  expect(sidebarTitles(root)).toEqual([
    "planner",
    "  coder",
    "site",
    "server",
    "shell",
  ]);
  const shell = restore.saves.at(-1)?.tabs.find((t) => t.id === 5);
  expect(shell).toMatchObject({ projectId: 2, cwd: String.raw`C:\code\p1` });
});

test("a planner moved to another project takes its sub-tab, and Cancel leaves both where they were", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);

  await drag(handleOf(root, "planner"), 100, 135);
  expect(root.querySelector(".confirm")?.textContent).toContain(
    "Its chat stays in p1.",
  );
  button(root, "Cancel").click();
  await settle();
  expect(root.querySelector(".confirm")).toBeNull();
  expect(restore.saves).toEqual([]);

  await drag(handleOf(root, "planner"), 100, 155);
  button(root, "Move").click();
  await settle();

  expect(sidebarTitles(root)).toEqual([
    "shell",
    "planner",
    "  coder",
    "site",
    "server",
  ]);
  expect(ids(restore.saves.at(-1))).toEqual([
    [4, 2, 3],
    [5, 1, null],
    [3, 2, null],
    [6, 2, null],
    [7, 2, null],
  ]);
});

test("a drag that leaves the sidebar still splits the chat", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);
  await open(root, "planner");

  await drag(handleOf(root, "shell"), 800, 300, () => {
    expect(root.querySelector(".split-drop")?.className).toBe(
      "split-drop over",
    );
    expect(root.querySelector(".drop-before, .drop-after, .drop-into")).toBe(
      null,
    );
  });

  expect(
    [...root.querySelectorAll(".tab-view")].map((v) => v.className),
  ).toEqual(["tab-view shown split-left", "tab-view shown split-right"]);
  expect(sidebarTitles(root)).toEqual([
    "planner",
    "  coder",
    "shell",
    "site",
    "server",
  ]);
});

function key(on: HTMLElement, arrow: "ArrowUp" | "ArrowDown"): void {
  on.focus();
  on.dispatchEvent(
    new KeyboardEvent("keydown", { key: arrow, altKey: true, bubbles: true }),
  );
}

test("Alt+Up and Alt+Down move the focused tab or project, and it keeps the focus", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);

  key(handleOf(root, "shell"), "ArrowUp");
  await settle();
  expect(sidebarTitles(root)).toEqual([
    "shell",
    "planner",
    "  coder",
    "site",
    "server",
  ]);
  expect(document.activeElement).toBe(handleOf(root, "shell"));

  // A tab at the end of its project stays in it.
  key(handleOf(root, "server"), "ArrowDown");
  key(header(root, "alpha"), "ArrowDown");
  await settle();
  expect(projectNames(root)).toEqual(["beta", "alpha"]);
  expect(sidebarTitles(root)).toEqual([
    "site",
    "server",
    "shell",
    "planner",
    "  coder",
  ]);
  expect(document.activeElement).toBe(header(root, "alpha"));
  expect(restore.saves.at(-1)?.projects.map((p) => p.id)).toEqual([2, 1]);
});

test("the order comes back after a restart", async () => {
  const first = restoring();
  const before = await renderApp(() => SAVED, first.core);
  await drag(header(before, "beta"), 100, 5);
  await drag(handleOf(before, "server"), 100, 35);
  const kept = first.saves.at(-1);
  if (!kept) throw new Error("nothing saved");
  await cleanup();

  const root = await renderApp(() => SAVED, restoring(kept).core);

  expect(projectNames(root)).toEqual(["beta", "alpha"]);
  expect(sidebarTitles(root)).toEqual([
    "server",
    "site",
    "planner",
    "  coder",
    "shell",
  ]);
});

test("a question whose move no longer applies goes away and moves nothing", async () => {
  const restore = restoring();
  const root = await renderApp(() => SAVED, restore.core);

  await drag(handleOf(root, "shell"), 100, 155);
  expect(root.querySelector(".confirm")?.textContent).toContain(
    "Move shell to beta?",
  );
  button(row(root, "site"), "Close site").click();
  await settle();

  expect(root.querySelector(".confirm")).toBeNull();
  expect(restore.saves.at(-1)?.tabs.find((t) => t.id === 5)?.projectId).toBe(1);
});
