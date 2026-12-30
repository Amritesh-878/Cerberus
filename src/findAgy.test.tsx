import { afterEach, expect, test } from "vitest";

import { type FindBatch, type FoundChat, fromWallClock } from "./chatSearch";
import {
  activeTitle,
  CHOICES,
  cleanup,
  click,
  field,
  press,
  ptyCore,
  renderApp,
  SAVED,
  sendOn,
  settle,
  sidebarTitles,
} from "./harness";
import type { ProgramChoice } from "./pty";
import type { SavedTab, SavedTree } from "./saved";
import { shownFirst } from "./tree";

afterEach(cleanup);

const AGY: ProgramChoice = {
  id: "agy",
  label: "Antigravity CLI",
  program: String.raw`C:\agy\agy.exe`,
  args: [],
  imagePasteKey: null,
  isShell: false,
  installCommand: null,
  installShell: null,
  searched: null,
};
const ALPHA = String.raw`C:\code\alpha`;
const BETA = String.raw`C:\code\beta`;

function tab(id: number, projectId: number, title: string): SavedTab {
  const program = title.startsWith("agy") ? "agy" : "claude";
  return {
    id,
    projectId,
    parentId: null,
    title,
    program,
    cwd: projectId === 1 ? ALPHA : BETA,
    account: program === "agy" ? null : 1,
  };
}

const TREE: SavedTree = {
  projects: [
    { id: 1, name: "alpha", folder: ALPHA },
    { id: 2, name: "beta", folder: BETA },
  ],
  tabs: [tab(3, 1, "planner"), tab(4, 2, "agy notes")],
  nextId: 5,
};

const CLAUDES: FoundChat = {
  id: "22222222-2222-4222-8222-222222222222",
  cli: "claude",
  account: 0,
  title: "Fix the api tests",
  folder: ALPHA,
  folderExists: true,
  last: new Date(2026, 10, 9, 10, 0).getTime(),
  group: "text",
  score: 0,
  place: "text",
  marks: [],
  snippet: null,
  openIn: null,
};
const AGYS: FoundChat = {
  ...CLAUDES,
  id: "aaaaaaaa-1111-4111-8111-111111111111",
  cli: "agy",
  account: null,
  title: "Plan the garden",
  folder: null,
  folderExists: false,
  // 12:30 on the user's clock, whatever zone the test runs in.
  last: Date.UTC(2026, 10, 9, 12, 30),
};

async function dialog(
  options: {
    tree?: SavedTree;
    resume?: () => unknown;
    active?: string;
    has?: number;
    searches?: boolean;
    /** Settles once the core has taken a search up. */
    taken?: () => Promise<void>;
  } = {},
) {
  const pty = ptyCore();
  const finds: unknown[] = [];
  const resumed: unknown[] = [];
  const moved: unknown[] = [];
  const saves: unknown[] = [];
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({ tree: options.tree ?? TREE, notice: null }),
    tree_save: (args: unknown) => {
      saves.push(args);
      return null;
    },
    chat_find: async (args: unknown) => {
      finds.push(args);
      await options.taken?.();
      return finds.length;
    },
    chat_find_close: () => null,
    chat_tab: () => options.has ?? null,
    agy_searches: () => options.searches ?? false,
    chat_resume: (args: unknown) => {
      resumed.push(args);
      return options.resume?.() ?? null;
    },
    tab_move_folder: (args: unknown) => {
      moved.push(args);
      return null;
    },
    "plugin:dialog|open": () => String.raw`D:\new\place`,
  });
  if (options.active !== undefined) {
    click(root.querySelector(".sidebar") ?? root, options.active);
    await settle();
  }
  press("F", { ctrlKey: true, shiftKey: true });
  await settle();
  const send = async (...batches: FindBatch[]) => {
    sendOn(finds.at(-1), "results", ...batches);
    await settle();
  };
  return { root, pty, finds, resumed, moved, saves, send };
}

function found(...chats: FoundChat[]): FindBatch {
  return { kind: "found", search: 1, chats };
}
const DONE: FindBatch = { kind: "done", search: 1, searched: 4 };
function antigravity(state: "listed" | "failed" | "missing"): FindBatch {
  const searched = state === "listed" ? 3 : 0;
  return { kind: "antigravity", search: 1, searched, state };
}

function rows(root: HTMLElement): (string | null)[] {
  return [...root.querySelectorAll(".find-row:not(.find-tab) .find-title")].map(
    (t) => t.textContent,
  );
}
function text(root: HTMLElement, selector: string): string {
  return root.querySelector(selector)?.textContent ?? "";
}
function options(root: HTMLElement): (string | null)[] {
  return [...root.querySelectorAll(".find-ask option")].map(
    (o) => o.textContent,
  );
}

test("Antigravity's chats sit among Claude's by time, named for their program", async () => {
  const { root, send } = await dialog();

  await send(found(CLAUDES), DONE, found(AGYS), antigravity("listed"));

  expect(rows(root)).toEqual(["Plan the garden", "Fix the api tests"]);
  const row = root.querySelector(".find-row:not(.find-tab)");
  expect(row?.querySelector(".find-meta")?.textContent).toBe("Antigravity CLI");
  expect(row?.querySelector(".find-meta svg")).not.toBeNull();
  expect(text(root, ".find-status")).toContain("2 of 7 chats");
  expect(text(root, ".find-status")).toContain(
    "Antigravity chats are found by title only.",
  );
});

test("a slow or failing Antigravity never holds or empties Claude's list", async () => {
  const { root, send } = await dialog();

  await send(found(CLAUDES), DONE);
  expect(rows(root)).toEqual(["Fix the api tests"]);
  expect(text(root, ".find-status")).toBe("1 of 4 chats");

  await send(antigravity("failed"));
  expect(rows(root)).toEqual(["Fix the api tests"]);
  expect(text(root, ".find-status")).toBe(
    "1 of 4 chatsAntigravity chats couldn't be listed.",
  );
});

test("an empty list waits for Antigravity before it says so, and a missing one is not named", async () => {
  const { root, send } = await dialog();

  await send(DONE);
  expect(text(root, ".find-status")).toBe("Searching Antigravity chats…");

  await send(antigravity("missing"));
  expect(text(root, ".find-status")).toBe("No chats yet");
});

test("a chat with every word hides the other program's close matches", async () => {
  const { root, send } = await dialog();

  await send(found({ ...CLAUDES, group: "close", score: 100 }), DONE);
  expect(text(root, ".find-status")).toBe("No chat has every word");
  await send(found({ ...AGYS, group: "name" }), antigravity("listed"));

  expect(rows(root)).toEqual(["Plan the garden"]);
});

test("opening one asks for the project, the shown one first, and resumes it there", async () => {
  const { root, pty, resumed, moved, saves, send } = await dialog({
    active: "agy notes",
  });
  await send(DONE, found(AGYS), antigravity("listed"));
  press("ArrowDown");
  press("ArrowDown");

  press("Enter");
  await settle();

  expect(options(root)).toEqual(["beta", "alpha"]);
  expect(text(root, ".find-ask")).toContain(
    "Antigravity doesn't say which folder a chat belongs to",
  );
  expect(document.activeElement?.textContent).toBe("Open");
  expect(resumed).toEqual([]);
  press("ArrowDown");
  await settle();
  click(root.querySelector(".find-ask") ?? root, "Open");
  await settle();
  await settle();

  expect(resumed).toEqual([{ tab: 5, session: AGYS.id }]);
  expect(moved).toEqual([]);
  const spawn = pty.spawned.at(-1);
  expect(field(spawn, "account")).toBeNull();
  expect(field(field(spawn, "request"), "program")).toBe(AGY.program);
  expect(field(field(spawn, "request"), "cwd")).toBe(ALPHA);
  expect(activeTitle(root)).toBe("Antigravity CLI");
  expect(root.querySelector(".find-chat")).toBeNull();
  expect(JSON.stringify(saves)).not.toContain("Plan the garden");
  expect(JSON.stringify(saves)).not.toContain(AGYS.id);
});

test("another folder can be picked, which is all there is with no project", async () => {
  const { root, pty, resumed, send } = await dialog({
    tree: { projects: [], tabs: [], nextId: 1 },
  });
  await send(DONE, found(AGYS), antigravity("listed"));
  press("Enter");
  await settle();

  expect(root.querySelector(".find-ask select")).toBeNull();
  expect(document.activeElement?.textContent).toBe("Choose a folder…");
  click(root.querySelector(".find-ask") ?? root, "Choose a folder…");
  await settle();
  await settle();

  expect(resumed).toHaveLength(1);
  expect(field(field(pty.spawned.at(-1), "request"), "cwd")).toBe(
    String.raw`D:\new\place`,
  );
});

test("a chat a tab already has shows as that tab and Enter goes to it", async () => {
  const { root, resumed, send } = await dialog({ has: 4 });
  await send(DONE, found({ ...AGYS, openIn: 4 }), antigravity("listed"));

  expect(rows(root)).toEqual([]);
  press("ArrowDown");
  press("Enter");
  await settle();

  expect(activeTitle(root)).toBe("agy notes");
  expect(resumed).toEqual([]);
});

test("a chat its tab has left since opens by itself instead of leading there", async () => {
  const { root, resumed, send } = await dialog({ active: "planner" });
  const box = root.querySelector<HTMLInputElement>(".find-chat input");
  if (!box) throw new Error("no search box");
  box.value = "garden";
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  await new Promise((resolve) => setTimeout(resolve, 200));
  await send({
    kind: "found",
    search: 2,
    chats: [{ ...AGYS, openIn: 4 }],
  });
  expect(root.querySelector(".find-tab .find-title")?.textContent).toBe(
    "agy notes",
  );

  press("Enter");
  await settle();

  expect(activeTitle(root)).toBe("planner");
  expect(rows(root)).toEqual(["Plan the garden"]);
  click(root.querySelector(".find-ask") ?? root, "Open");
  await settle();
  await settle();
  expect(resumed).toHaveLength(1);
});

test("a chat another tab took meanwhile opens nothing and says why", async () => {
  const { root, send } = await dialog({
    resume: () => {
      throw new Error("that chat is already open in another tab");
    },
  });
  await send(DONE, found(AGYS), antigravity("listed"));
  press("ArrowDown");
  press("ArrowDown");
  press("Enter");
  await settle();
  click(root.querySelector(".find-ask") ?? root, "Open");
  await settle();
  await settle();

  expect(text(root, ".find-chat .error")).toContain("already open");
  expect(sidebarTitles(root)).toEqual(["planner", "agy notes"]);
});

test("Escape leaves the question, then the dialog", async () => {
  const { root, send } = await dialog();
  await send(DONE, found(AGYS), antigravity("listed"));
  press("ArrowDown");
  press("ArrowDown");
  press("Enter");
  await settle();

  press("Escape");
  await settle();
  expect(root.querySelector(".find-ask")).toBeNull();
  expect(document.activeElement?.tagName).toBe("INPUT");
  press("Escape");
  await settle();
  expect(root.querySelector(".find-chat")).toBeNull();
});

test("a chat already picked stays picked when Antigravity's land above it", async () => {
  const { root, send } = await dialog();
  await send(found(CLAUDES), DONE);
  press("ArrowDown");
  press("ArrowDown");

  await send(found(AGYS), antigravity("listed"));

  expect(text(root, '.find-row[aria-selected="true"] .find-title')).toBe(
    "Fix the api tests",
  );
});

test("the first row is picked at once when Antigravity's hide the picked one", async () => {
  const { root, finds, send } = await dialog();
  const box = root.querySelector<HTMLInputElement>(".find-chat input");
  if (!box) throw new Error("no search box");
  // No tab matches, so the list holds chats alone.
  box.value = "garden zebra";
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  await new Promise((resolve) => setTimeout(resolve, 200));
  await settle();
  expect(finds).toHaveLength(2);
  const close = { ...CLAUDES, group: "close" as const, score: 100 };
  const other = { ...close, id: "33333333-3333-4333-8333-333333333333" };
  await send({ kind: "found", search: 2, chats: [close, other] });
  press("ArrowDown");

  await send({
    kind: "found",
    search: 2,
    chats: [{ ...AGYS, group: "name" }],
  });

  expect(text(root, '.find-row[aria-selected="true"] .find-title')).toBe(
    "Plan the garden",
  );
  press("Enter");
  await settle();
  expect(root.querySelector(".find-ask")).not.toBeNull();
});

function type(root: HTMLElement, words: string): void {
  const box = root.querySelector<HTMLInputElement>(".find-chat input");
  if (!box) throw new Error("no search box");
  box.value = words;
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
}
async function look(root: HTMLElement, words: string): Promise<void> {
  type(root, words);
  await new Promise((resolve) => setTimeout(resolve, 200));
  await settle();
}

test("the last row opens Antigravity's own search, the words as one argument", async () => {
  const { root, pty, saves, send } = await dialog({
    searches: true,
    active: "agy notes",
  });
  expect(rows(root), "nothing to look for yet").toEqual([]);
  const words = ` -say "hi" & %PATH%`;
  await look(root, words);
  await send(
    { kind: "found", search: 2, chats: [CLAUDES] },
    { kind: "done", search: 2, searched: 4 },
  );
  expect(rows(root)).toEqual(["Fix the api tests", "Search in Antigravity"]);
  expect(text(root, ".find-status")).toContain("1 of 4 chats");

  press("ArrowDown");
  await send(
    { kind: "found", search: 2, chats: [AGYS] },
    { kind: "antigravity", search: 2, searched: 3, state: "listed" },
  );
  expect(text(root, SELECTED), "a chat that came in between").toBe(
    "Search in Antigravity",
  );
  press("Enter");
  await settle();

  expect(root.querySelector(".find-chat")).toBeNull();
  const request = field(pty.spawned.at(-1), "request");
  expect(field(request, "program")).toBe(AGY.program);
  expect(field(request, "args")).toEqual(["agentview", "--", words.trim()]);
  expect(field(request, "cwd")).toBe(BETA);
  expect(activeTitle(root)).toBe("Antigravity CLI");
  expect(JSON.stringify(saves), "words are never saved").not.toContain("say");

  const { length } = pty.spawned;
  sendOn(pty.spawned.at(-1), "events", { exitCode: 0 });
  await settle();
  click(root.querySelector(".exit-bar") ?? root, "Start again");
  await settle();
  expect(pty.spawned).toHaveLength(length + 1);
  expect(field(field(pty.spawned.at(-1), "request"), "args")).toEqual([]);
});

const SELECTED = '.find-row[aria-selected="true"] .find-title';

test("Enter starts no search of Antigravity's own while results are still coming", async () => {
  const { root, pty, send } = await dialog({
    searches: true,
    active: "agy notes",
  });
  const { length } = pty.spawned;
  await look(root, "garden");
  expect(rows(root)).toEqual(["Search in Antigravity"]);
  expect(text(root, SELECTED)).toBe("");
  press("Enter");
  await send({ kind: "done", search: 2, searched: 4 });
  expect(text(root, SELECTED), "Antigravity's list is still out").toBe("");
  press("Enter");
  await settle();
  expect(pty.spawned).toHaveLength(length);

  await send({ kind: "found", search: 2, chats: [AGYS] });
  expect(text(root, SELECTED)).toBe("Plan the garden");
  press("Enter");
  await settle();
  expect(root.querySelector(".find-ask")).not.toBeNull();
  expect(pty.spawned).toHaveLength(length);
});

test("with every result in and none found, Enter opens Antigravity's own search, but not for newer words", async () => {
  const { root, pty, send } = await dialog({
    searches: true,
    active: "agy notes",
  });
  const { length } = pty.spawned;
  await look(root, "garden");
  await send(
    { kind: "done", search: 2, searched: 4 },
    { kind: "antigravity", search: 2, searched: 3, state: "listed" },
  );
  expect(text(root, SELECTED)).toBe("Search in Antigravity");

  type(root, "gardens");
  await settle();
  expect(text(root, SELECTED), "the results are the old words'").toBe("");
  press("Enter");
  await settle();
  expect(pty.spawned).toHaveLength(length);

  type(root, "garden");
  await settle();
  press("Enter");
  await settle();
  expect(pty.spawned).toHaveLength(length + 1);
});

test("the core gets one search at a time, and only the newest that waits", async () => {
  const waiting: (() => void)[] = [];
  const { root, finds } = await dialog({
    taken: () =>
      new Promise((resolve) => {
        waiting.push(resolve);
      }),
  });
  const asked = () => finds.map((find) => (find as { query: string }).query);
  await look(root, "gar");
  await look(root, "garden");
  expect(asked()).toEqual([""]);

  waiting.shift()?.();
  await settle();
  expect(asked()).toEqual(["", "garden"]);

  await look(root, "gardens");
  press("Escape");
  waiting.shift()?.();
  await settle();
  expect(asked(), "closed meanwhile").toEqual(["", "garden"]);
});

test("a pause on one letter doesn't keep the next search from being complete", async () => {
  const { root, pty, finds, send } = await dialog({
    searches: true,
    active: "agy notes",
  });
  const { length } = pty.spawned;
  await send(found(CLAUDES), DONE);
  await look(root, "ga");
  await look(root, "g");
  await send({ kind: "found", search: 2, chats: [AGYS] });
  expect(rows(root), "the search before the one letter").toEqual([]);
  await look(root, "garden");
  expect(finds).toHaveLength(3);
  await send(
    { kind: "done", search: 3, searched: 4 },
    { kind: "antigravity", search: 3, searched: 3, state: "listed" },
  );

  expect(text(root, SELECTED)).toBe("Search in Antigravity");
  press("Enter");
  await settle();
  expect(pty.spawned).toHaveLength(length + 1);
});

test("an arrow key or the pointer chooses Antigravity's own search before the results are in", async () => {
  const { root, pty } = await dialog({ searches: true, active: "agy notes" });
  const { length } = pty.spawned;
  await look(root, "garden");
  root
    .querySelector(".find-row")
    ?.dispatchEvent(new PointerEvent("pointermove", { bubbles: true }));
  expect(text(root, SELECTED)).toBe("Search in Antigravity");
  type(root, "gardens");
  expect(text(root, SELECTED), "new words, nothing chosen").toBe("");

  press("ArrowDown");
  press("Enter");
  await settle();
  expect(pty.spawned).toHaveLength(length + 1);
});

const chatTab = (id: number): SavedTab => ({
  ...tab(id, 2, "Antigravity CLI"),
  program: "agy",
  account: null,
});

test("a chosen tab keeps the choice when rows move and gives it to none when it goes", async () => {
  const { root, pty, send } = await dialog({
    // Only a tab with its default name shows its chat's title.
    tree: { ...TREE, tabs: [chatTab(4), chatTab(5)] },
    searches: true,
  });
  press("Escape");
  for (const row of root.querySelectorAll<HTMLElement>(".tab-select")) {
    row.click();
    await settle();
  }
  press("F", { ctrlKey: true, shiftKey: true });
  await settle();
  const [first, second] = pty.spawned;
  const { length } = pty.spawned;
  const titled = async (at: unknown, title: string) => {
    sendOn(at, "events", { agy: "up", title });
    await settle();
  };
  const tabTitles = () =>
    [...root.querySelectorAll(".find-tab .find-title")].map(
      (t) => t.textContent,
    );
  await titled(second, "Plan the garden");
  await look(root, "garden");
  expect(tabTitles()).toEqual(["Plan the garden"]);
  root
    .querySelector(".find-tab")
    ?.dispatchEvent(new PointerEvent("pointermove", { bubbles: true }));

  await titled(first, "garden");
  expect(tabTitles(), "a better match lands above").toEqual([
    "garden",
    "Plan the garden",
  ]);
  expect(text(root, SELECTED)).toBe("Plan the garden");

  await titled(first, "other");
  await titled(second, "unrelated");
  expect(rows(root)).toEqual(["Search in Antigravity"]);
  expect(tabTitles()).toEqual([]);
  expect(text(root, SELECTED)).toBe("");
  press("Enter");
  await settle();
  expect(pty.spawned).toHaveLength(length);

  await send({ kind: "found", search: 2, chats: [AGYS] });
  expect(text(root, SELECTED)).toBe("Plan the garden");
});

test("Antigravity's own search is not offered by an agy without it or for one letter", async () => {
  const old = await dialog();
  await look(old.root, "garden");
  expect(rows(old.root)).toEqual([]);
  await cleanup();

  const { root } = await dialog({ searches: true });
  await look(root, "g");
  expect(rows(root)).toEqual([]);
  await look(root, "garden");
  expect(rows(root)).toEqual(["Search in Antigravity"]);
});

test("the helpers: a wall clock time and the shown project first", () => {
  expect(fromWallClock(AGYS.last)).toBe(
    new Date(2026, 10, 9, 12, 30).getTime(),
  );
  const projects = TREE.projects;
  expect(shownFirst(projects, 2).map((p) => p.id)).toEqual([2, 1]);
  expect(shownFirst(projects, undefined)).toEqual(projects);
});
