import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import { type TabWork, workSummary, workText } from "./closing";
import {
  button,
  cleanup,
  click,
  field,
  open,
  press,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
  sidebarTitles,
} from "./harness";
import type { SavedTree } from "./saved";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\alpha`;
const TREE: SavedTree = {
  projects: [
    { id: 1, name: "alpha", folder: FOLDER },
    { id: 2, name: "beta", folder: FOLDER },
  ],
  tabs: [
    { id: 3, projectId: 1, title: "planner", program: "claude" },
    { id: 4, projectId: 1, title: "gemini", program: "agy" },
    { id: 5, projectId: 1, title: "server", program: "powershell" },
    { id: 6, projectId: 2, title: "other", program: "claude" },
  ].map((tab) => ({ ...tab, parentId: null, cwd: FOLDER, account: 1 })),
  nextId: 7,
};

const IDLE: Omit<TabWork, "tab"> = {
  chat: null,
  tasks: 0,
  command: false,
  unseen: false,
};
const PLANNER: TabWork = { ...IDLE, tab: 3, tasks: 2 };
const GEMINI: TabWork = { ...IDLE, tab: 4, chat: "asking" };
const SERVER: TabWork = { ...IDLE, tab: 5, command: true };

/** The app over a core where `work` runs; `calls` lists what the window was told. */
async function app(work: () => TabWork[]) {
  const pty = ptyCore();
  const calls: string[] = [];
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    tree_load: () => ({ tree: TREE, ended: [], notice: null }),
    tabs_work: (args) => {
      const asked = field(args, "tabs") as number[];
      return work().filter((w) => asked.includes(w.tab));
    },
    window_close_shown: () => {
      calls.push("shown");
    },
    window_close_now: () => {
      calls.push("close");
    },
  });
  return { root, killed: pty.killed, calls };
}

function question(): HTMLElement | null {
  return document.querySelector<HTMLElement>('.sheet[role="alertdialog"]');
}

const ALL = ["planner", "gemini", "server", "other"];

async function closeRow(root: HTMLElement, title: string): Promise<void> {
  click(row(root, title), `Close ${title}`);
  await settle();
}

test("closing a chat with background tasks asks, and Keep open leaves it as it was", async () => {
  const { root, killed } = await app(() => [PLANNER]);
  await open(root, "planner");

  await closeRow(root, "planner");

  expect(question()?.textContent).toContain("Close alpha / planner?");
  expect(question()?.textContent).toContain(
    "2 background tasks are still running.",
  );
  expect(document.activeElement).toBe(button(root, "Keep open"));

  click(root, "Keep open");
  await settle();
  expect(question()).toBeNull();
  expect(sidebarTitles(root)).toEqual(ALL);
  expect(killed).toEqual([]);
});

test("Escape keeps the tab, and End and close ends it", async () => {
  const { root, killed } = await app(() => [PLANNER]);
  await open(root, "planner");

  await closeRow(root, "planner");
  press("Escape");
  await settle();
  expect(question()).toBeNull();
  expect(sidebarTitles(root)).toEqual(ALL);

  await closeRow(root, "planner");
  click(root, "End and close");
  await settle();
  expect(question()).toBeNull();
  expect(sidebarTitles(root)).toEqual(["gemini", "server", "other"]);
  expect(killed).toEqual([1]);
});

test("the shortcut asks too, and no second one runs under the question", async () => {
  const { root } = await app(() => [GEMINI]);
  await open(root, "gemini");
  const closeTab = { ctrlKey: true, shiftKey: true };

  press("W", closeTab);
  await settle();
  expect(question()?.textContent).toContain(
    "The chat is waiting for your answer.",
  );

  press("W", closeTab);
  await settle();
  click(root, "Keep open");
  await settle();
  expect(question()).toBeNull();
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("a shell with a command running asks, and one at its prompt closes at once", async () => {
  let work = [SERVER];
  const { root } = await app(() => work);
  await open(root, "server");

  await closeRow(root, "server");
  expect(question()?.textContent).toContain("A command is still running.");
  click(root, "Keep open");
  await settle();

  work = [];
  await closeRow(root, "server");
  expect(question()).toBeNull();
  expect(sidebarTitles(root)).toEqual(["planner", "gemini", "other"]);
});

test("removing a project asks once for all its tabs, in place of its own question", async () => {
  const { root } = await app(() => [PLANNER, SERVER]);

  click(root, "Remove alpha");
  await settle();

  expect(document.querySelectorAll('[role="alertdialog"]')).toHaveLength(1);
  expect(root.querySelector(".confirm")).toBeNull();
  const text = question()?.textContent;
  expect(text).toContain("Remove alpha and close its tabs?");
  expect(text).toContain(
    "alpha / planner: 2 background tasks are still running.",
  );
  expect(text).toContain("alpha / server: A command is still running.");

  click(root, "End and close");
  await settle();
  expect(sidebarTitles(root)).toEqual(["other"]);
});

test("a project with nothing running keeps its own question, and work begun meanwhile asks again", async () => {
  let work: TabWork[] = [];
  const { root } = await app(() => work);

  click(root, "Remove alpha");
  await settle();
  expect(question()).toBeNull();
  expect(root.querySelector(".confirm")?.textContent).toContain(
    "Close 3 tabs and remove alpha?",
  );

  work = [PLANNER];
  click(root, "Remove");
  await settle();
  expect(question()?.textContent).toContain("2 background tasks");
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("closing the window asks once for every tab, and only a yes closes it", async () => {
  const { root, calls } = await app(() => []);

  await emitEvent("window-close", [PLANNER, GEMINI]);
  await settle();
  const text = question()?.textContent;
  expect(text).toContain("Close Cerberus?");
  expect(text).toContain("alpha / planner:");
  expect(text).toContain("alpha / gemini:");
  expect(calls).toEqual(["shown"]);

  click(root, "Keep open");
  await settle();
  expect(calls).toEqual(["shown"]);

  await emitEvent("window-close", [PLANNER]);
  await settle();
  click(root, "End and close");
  await settle();
  expect(calls).toEqual(["shown", "shown", "close"]);
});

test("a core that can't say what runs is asked about, not taken for idle", async () => {
  const { root } = await app(() => {
    throw new Error("no answer");
  });

  await closeRow(root, "planner");

  expect(question()?.textContent).toContain("couldn't check what is running");
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("each thing under way is said, and what can't be seen is not called idle", () => {
  expect(workText({ ...IDLE, tab: 1, chat: "working", unseen: true })).toBe(
    "The chat is still working. Cerberus can't see whether it has background tasks.",
  );
  expect(workText({ ...IDLE, tab: 1, tasks: 1 })).toBe(
    "1 background task is still running.",
  );
  expect(workSummary([])).toBeUndefined();
  expect(
    workSummary([PLANNER, GEMINI, SERVER, { ...PLANNER, chat: "working" }]),
  ).toBe(
    "1 chat still working, 1 chat waiting for your answer, 4 background tasks, 1 command in a shell tab",
  );
});
