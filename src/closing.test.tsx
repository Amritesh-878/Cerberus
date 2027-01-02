import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import { endsText, type TabWork, workSummary, workText } from "./closing";
import {
  button,
  cleanup,
  click,
  emit,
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
  unchecked: false,
  unseen: false,
  marks: [],
  line: null,
};
const PLANNER: TabWork = { ...IDLE, tab: 3, tasks: 2 };
const GEMINI: TabWork = { ...IDLE, tab: 4, chat: "asking" };
const SERVER: TabWork = { ...IDLE, tab: 5, command: true };

/** The app over a core where `work` runs; `calls` lists what the window was told. */
async function app(
  work: () => TabWork[] | Promise<TabWork[]>,
  ended: number[] = [],
) {
  const pty = ptyCore();
  const calls: string[] = [];
  const resumed: unknown[] = [];
  let started = 0;
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    tree_load: () => ({ tree: TREE, ended, notice: null }),
    resume_chat: (args) => {
      resumed.push(field(args, "tab"));
    },
    close_check: async (args) => {
      const asked = field(args, "tabs") as number[];
      const check = ++started;
      const found = await work();
      return { check, work: found.filter((w) => asked.includes(w.tab)) };
    },
    close_kept: () => started,
    window_close_shown: (args) => {
      calls.push(`shown ${String(field(args, "check"))}`);
    },
    window_close_now: (args) => {
      calls.push(`close ${String(field(args, "check"))}`);
    },
  });
  return {
    root,
    killed: pty.killed,
    calls,
    resumed,
    /** The user types `claude` in the ended tab's shell. */
    startsByHand: async () => {
      emit(pty.spawned, pty.spawned.length - 1, {
        chat: "started",
        cwd: null,
        wrapped: false,
        cli: "claude",
      });
      await settle();
    },
    /** That chat ends again without a message, so the tab is on its ended chat as before. */
    endsByHand: async () => {
      emit(pty.spawned, pty.spawned.length - 1, {
        chat: "ended",
        saved: false,
      });
      await settle();
    },
    /** The window's own check, which the core starts and answers later. */
    windowCheck: () => {
      const check = ++started;
      return (work: TabWork[] | null, services: string[] = []) =>
        emitEvent("window-close", { check, work, services });
    },
  };
}

/** A look at what runs that ends only when the test says so. */
function held() {
  const looks: ((work: TabWork[]) => void)[] = [];
  return {
    looks,
    work: () =>
      new Promise<TabWork[]>((resolve) => {
        looks.push(resolve);
      }),
  };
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
  expect(question()?.textContent).toContain("Closing ends what is running.");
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
  const { root, calls, windowCheck } = await app(() => []);

  await windowCheck()([PLANNER, GEMINI]);
  await settle();
  const text = question()?.textContent;
  expect(text).toContain("Close Cerberus?");
  expect(text).toContain("alpha / planner:");
  expect(text).toContain("alpha / gemini:");
  expect(calls).toEqual(["shown 1"]);

  click(root, "Keep open");
  await settle();
  expect(calls).toEqual(["shown 1"]);

  await windowCheck()([PLANNER]);
  await settle();
  click(root, "End and close");
  await settle();
  expect(calls).toEqual(["shown 1", "shown 2", "close 2"]);
});

test("closing the window names the services that would stop, also with no work in a tab", async () => {
  const { root, calls, windowCheck } = await app(() => []);

  await windowCheck()([], ["Tunnel"]);
  await settle();
  expect(question()?.textContent).toContain(
    "Services: Tunnel is still running.",
  );
  click(root, "Keep open");
  await settle();
  expect(calls).toEqual(["shown 1"]);

  await windowCheck()([PLANNER], ["Tunnel", "Dev server", "Docs"]);
  await settle();
  expect(question()?.textContent).toContain("alpha / planner:");
  expect(question()?.textContent).toContain(
    "Tunnel, Dev server and Docs are still running.",
  );
  click(root, "End and close");
  await settle();
  expect(calls).toEqual(["shown 1", "shown 2", "close 2"]);
});

test("a window check that ends after Keep open neither asks nor closes", async () => {
  for (const found of [[PLANNER], []]) {
    const { root, calls, windowCheck } = await app(() => []);
    await windowCheck()([PLANNER]);
    await settle();
    const answer = windowCheck();

    click(root, "Keep open");
    await answer(found);
    await settle();

    expect(question()).toBeNull();
    expect(calls).toEqual(["shown 1"]);
    await cleanup();
  }
});

test("a window check that finds nothing under its open question closes it", async () => {
  const { calls, windowCheck } = await app(() => []);
  await windowCheck()([PLANNER]);
  await settle();

  await windowCheck()([]);
  await settle();

  expect(calls).toEqual(["shown 1", "close 2"]);
});

test("a tab check that ends after Keep open neither asks nor closes the tab", async () => {
  for (const found of [[PLANNER], []]) {
    const { looks, work } = held();
    const { root, killed, windowCheck } = await app(work);
    await open(root, "planner");
    await closeRow(root, "planner");
    await windowCheck()([GEMINI]);
    await settle();
    expect(question()?.textContent).toContain("Close Cerberus?");

    click(root, "Keep open");
    looks[0]?.(found);
    await settle();

    expect(question()).toBeNull();
    expect(sidebarTitles(root)).toEqual(ALL);
    expect(killed).toEqual([]);
    await cleanup();
  }
});

test("a tab check that ends under a newer window question leaves it up", async () => {
  const { looks, work } = held();
  const { root, windowCheck } = await app(work);
  await closeRow(root, "planner");
  await windowCheck()([GEMINI]);
  await settle();

  looks[0]?.([]);
  await settle();

  expect(question()?.textContent).toContain("Close Cerberus?");
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("a window check older than the tab question on screen does not replace it", async () => {
  const { root, calls, windowCheck } = await app(() => [PLANNER]);
  const answer = windowCheck();
  await closeRow(root, "planner");

  await answer([GEMINI]);
  await settle();

  expect(question()?.textContent).toContain("Close alpha / planner?");
  expect(calls).toEqual([]);
});

test("after Keep open a tab closes again on the next press", async () => {
  const { looks, work } = held();
  const { root, windowCheck } = await app(work);
  await closeRow(root, "planner");
  await closeRow(root, "planner");
  expect(looks, "one check for two presses").toHaveLength(1);
  await windowCheck()([GEMINI]);
  await settle();
  click(root, "Keep open");
  await settle();

  await closeRow(root, "planner");
  looks[1]?.([]);
  await settle();

  expect(sidebarTitles(root)).toEqual(["gemini", "server", "other"]);
});

test("a project's own question opens only while its header still shows it", async () => {
  const { looks, work } = held();
  const { root } = await app(work);
  click(root, "Remove alpha");
  await settle();
  root.querySelector(".project-name")?.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "ArrowDown",
      altKey: true,
      bubbles: true,
    }),
  );
  await settle();
  expect(root.querySelector(".project-name")?.textContent).toBe("beta");

  looks[0]?.([]);
  await settle();

  expect(root.querySelector(".confirm")).toBeNull();
});

test("a window whose tabs could not be read is asked about", async () => {
  const { windowCheck } = await app(() => []);

  await windowCheck()(null);
  await settle();

  expect(question()?.textContent).toContain("couldn't check what is running");
});

test("each thing under way is said, and what can't be seen is not called idle", () => {
  expect(workText({ ...IDLE, tab: 1, chat: "working", unseen: true })).toBe(
    "The chat is still working. Cerberus can't see whether it has background tasks.",
  );
  expect(workText({ ...IDLE, tab: 1, tasks: 1 })).toBe(
    "1 background task is still running.",
  );
  expect(workText({ ...IDLE, tab: 1, unchecked: true })).toBe(
    "Cerberus couldn't check whether a command is running.",
  );
  expect(workSummary([{ ...IDLE, tab: 1, unchecked: true }])).toBe(
    "1 shell tab Cerberus couldn't check",
  );
  expect(workSummary([])).toBeUndefined();
  expect(
    workSummary([PLANNER, GEMINI, SERVER, { ...PLANNER, chat: "working" }]),
  ).toBe(
    "1 chat still working, 1 chat waiting for your answer, 4 background tasks, 1 command in a shell tab",
  );
});

test("only a closed shell's command is said to get time, and only on Windows", () => {
  const ends = "Closing ends what is running.";
  const time = `${ends} Programs get a few seconds to shut down.`;

  expect(endsText("tab", [SERVER], "other")).toBe(time);
  expect(endsText("project", [PLANNER, SERVER], "other")).toBe(time);
  expect(endsText("tab", [PLANNER], "other")).toBe(ends);
  expect(endsText("window", [SERVER], "other")).toBe(ends);
  expect(endsText("tab", [SERVER], "mac")).toBe(ends);
  expect(endsText("tab", [SERVER], "linux")).toBe(ends);
  expect(endsText("resume", [SERVER], "other")).toBe(
    "Resuming ends what is running.",
  );
});

async function pickResume(root: HTMLElement): Promise<void> {
  row(root, "planner").dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
  click(root.querySelector(".tab-menu") ?? root, "Resume chat");
  await settle();
}

test("Resume chat asks first when the tab's shell runs something", async () => {
  const { root, resumed } = await app(
    () => [{ ...IDLE, tab: 3, command: true }],
    [3],
  );
  await open(root, "planner");

  await pickResume(root);
  expect(question()?.textContent).toContain(
    "End the shell and resume the chat?",
  );
  expect(question()?.textContent).toContain("A command is still running.");
  expect(question()?.textContent).toContain("Resuming ends what is running.");
  expect(resumed).toEqual([]);

  click(root, "Keep the shell");
  await settle();
  expect(question()).toBeNull();
  expect(resumed).toEqual([]);

  await pickResume(root);
  click(root, "End and resume");
  await settle();
  expect(resumed).toEqual([3]);
});

test("Resume chat asks nothing while the shell is at its prompt", async () => {
  const { root, resumed } = await app(() => [], [3]);
  await open(root, "planner");

  await pickResume(root);

  expect(question()).toBeNull();
  expect(resumed).toEqual([3]);
});

test("Resume chat does nothing once a chat was started by hand while it looked", async () => {
  for (const asks of [false, true]) {
    const look = held();
    const { root, resumed, startsByHand } = await app(look.work, [3]);
    await open(root, "planner");
    await pickResume(root);
    if (!asks) await startsByHand();

    look.looks[0]?.(asks ? [{ ...IDLE, tab: 3, command: true }] : []);
    await settle();
    await settle();
    if (asks) {
      await startsByHand();
      const go = [...root.querySelectorAll("button")].find(
        (b) => b.textContent === "End and resume",
      );
      go?.click();
      await settle();
    }

    expect(resumed, `asked: ${String(asks)}`).toEqual([]);
    await cleanup();
  }
});

test("a Resume chat question that no longer holds never comes back", async () => {
  const { root, resumed, startsByHand, endsByHand } = await app(
    () => [{ ...IDLE, tab: 3, command: true }],
    [3],
  );
  await open(root, "planner");
  await pickResume(root);
  expect(question()).not.toBeNull();

  await startsByHand();
  expect(question()).toBeNull();
  await endsByHand();
  expect(question()).toBeNull();

  await pickResume(root);
  expect(question()?.textContent).toContain("A command is still running.");
  click(root, "End and resume");
  await settle();
  expect(resumed).toEqual([3]);
});
