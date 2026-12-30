import { afterEach, expect, test } from "vitest";

import {
  cleanup,
  click,
  emit,
  field,
  open,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import type { SavedTree } from "./saved";
import {
  AGY_TRUST_HINT,
  agyAsksTrust,
  promptedFolder,
  trustHint,
} from "./trustPrompt";

afterEach(cleanup);

const PLANS = String.raw`C:\code\my app\Plans`;
const OTHER = String.raw`C:\code\Plans`;
const ASKS = "This session hasn't worked here before.";

test("the prompt's folder is found whole, wrapped or framed, and only among the tab's own", () => {
  const dirs = [OTHER, PLANS];
  const asked = (...lines: string[]) => promptedFolder(lines, dirs);
  expect(asked("Adding a new directory:", PLANS, ASKS)).toBe(PLANS);
  expect(asked(`\u2502 ${PLANS}   \u2502`, `\u2502 ${ASKS} \u2502`)).toBe(
    PLANS,
  );
  expect(
    asked(String.raw`  C:\code\my   `, String.raw`  app\Plans  `, ASKS),
  ).toBe(PLANS);
  expect(
    asked("c:/code/plans/", "This session hasn\u2019t worked", "here before."),
  ).toBe(OTHER);
  expect(asked(String.raw`D:\Plans`, ASKS)).toBeUndefined();
  expect(asked(String.raw`C:\code\Plans\old`, ASKS)).toBeUndefined();
  expect(asked(PLANS, "some other question")).toBeUndefined();

  const joined = String.raw`C:\code\myapp\Plans`;
  expect(promptedFolder([PLANS, ASKS], [joined, PLANS])).toBe(PLANS);
  // Wrapped, the two read alike, so neither is guessed.
  const halves = [String.raw`C:\code\my`, String.raw`app\Plans`, ASKS];
  expect(promptedFolder(halves, [joined, PLANS])).toBeUndefined();
});

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\alpha` }],
  tabs: [
    {
      id: 2,
      projectId: 1,
      parentId: null,
      title: "chat",
      program: "claude",
      cwd: String.raw`C:\code\alpha`,
      account: 1,
      dirs: [PLANS, OTHER],
    },
  ],
  nextId: 3,
};

test("the trust question shows one hint, whose button opens a tab there and answers nothing", async () => {
  const pty = ptyCore();
  const writes: unknown[] = [];
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    pty_write: (args: unknown) => writes.push(args),
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
  });
  await open(root, "chat");
  const ask = () => {
    emit(pty.spawned, 0, [
      ...new TextEncoder().encode(`${PLANS}\r\n${ASKS}\r\n`),
    ]);
  };
  const hint = () => root.querySelector<HTMLElement>(".tab-alert");
  ask();
  await expect.poll(() => hint()?.textContent).toContain(trustHint("work"));

  click(hint() ?? root, "Open a tab there");
  await settle();

  expect(writes).toEqual([]);
  expect(pty.spawned).toHaveLength(2);
  expect(field(field(pty.spawned[1], "request"), "cwd")).toBe(PLANS);
  expect(field(pty.spawned[1], "account")).toBe(1);

  await open(root, "chat");
  ask();
  await new Promise((resolve) => setTimeout(resolve, 600));
  expect(hint()).toBeNull();
});

test("a hint held back by another note shows once that note is dismissed, with no new output", async () => {
  const pty = ptyCore();
  const root = await renderApp(
    () => ({ ...SAVED, panel: { ...SAVED.panel, open: true } }),
    {
      ...pty.core,
      panel_changes: () => ({ kind: "notRepo" }),
      panel_prs: () => [],
      panel_connectors: () => ({ servers: [], unreadable: [] }),
      panel_skills: () => [],
      tree_load: () => ({ tree: TREE, notice: null }),
      tree_save: () => null,
    },
  );
  await open(root, "chat");
  const hint = () => root.querySelector<HTMLElement>(".tab-alert");
  emit(pty.spawned, 0, { state: "asking" });
  await settle();
  click(root, "Compact");
  await settle();
  expect(hint()?.textContent).toContain("Answer the chat's question first.");
  emit(pty.spawned, 0, [
    ...new TextEncoder().encode(`${PLANS}\r\n${ASKS}\r\n`),
  ]);
  await new Promise((resolve) => setTimeout(resolve, 600));
  expect(hint()?.textContent).not.toContain("hasn't trusted");

  click(hint() ?? root, "Dismiss");
  await expect.poll(() => hint()?.textContent).toContain(trustHint("work"));
});

test("a second folder's question replaces the first one's hint, so its button opens the folder asked about", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
  });
  await open(root, "chat");
  const hint = () => root.querySelector<HTMLElement>(".tab-alert");
  const ask = (folder: string) => {
    emit(pty.spawned, 0, [
      ...new TextEncoder().encode(`\x1b[2J\x1b[H${folder}\r\n${ASKS}\r\n`),
    ]);
  };
  ask(PLANS);
  await expect.poll(() => hint()?.textContent).toContain(trustHint("work"));
  ask(OTHER);
  await new Promise((resolve) => setTimeout(resolve, 600));

  click(hint() ?? root, "Open a tab there");
  await settle();

  expect(field(field(pty.spawned[1], "request"), "cwd")).toBe(OTHER);
});

test("the trust question is read in a hidden tab too", async () => {
  const pty = ptyCore();
  const [chat] = TREE.tabs;
  if (!chat) throw new Error("no chat");
  const other = { ...chat, id: 3, title: "other", dirs: [] };
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    tree_load: () => ({
      tree: { ...TREE, tabs: [chat, other], nextId: 4 },
      notice: null,
    }),
    tree_save: () => null,
  });
  await open(root, "chat");
  await open(root, "other");
  emit(pty.spawned, 0, [
    ...new TextEncoder().encode(`${PLANS}\r\n${ASKS}\r\n`),
  ]);
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(root.querySelector(".tab-alert")).toBeNull();

  await open(root, "chat");
  expect(root.querySelector(".tab-alert")).not.toBeNull();
});

const AGY_ASKS = [
  "Accessing workspace:",
  "",
  String.raw`C:\code\alpha`,
  "",
  "Do you trust the contents of this project?",
  "",
  "> Yes, I trust this folder",
  "  No, exit",
];

test("Antigravity's question is known by its text and its answer, also in a narrow pane", () => {
  expect(agyAsksTrust(AGY_ASKS)).toBe(true);
  const narrow = ["Do you trust the contents of  ", "this project?"];
  expect(agyAsksTrust([...narrow, "> Yes, I trust this folder"])).toBe(true);
  expect(agyAsksTrust(["Do you trust the contents of this project?"])).toBe(
    false,
  );
});

/** A tab whose Antigravity is started, what it draws, and the note over it. */
async function agyTab() {
  const pty = ptyCore();
  const writes: unknown[] = [];
  const [chat] = TREE.tabs;
  if (!chat) throw new Error("no chat");
  const agy = { ...chat, program: "agy", account: null, dirs: [] };
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    pty_write: (args: unknown) => writes.push(args),
    tree_load: () => ({ tree: { ...TREE, tabs: [agy] }, notice: null }),
    tree_save: () => null,
  });
  await open(root, "chat");
  const draw = (text: string) => {
    const at = pty.spawned.length - 1;
    emit(pty.spawned, at, [...new TextEncoder().encode(text)]);
  };
  const ask = () => {
    draw(`\x1b[2J\x1b[H${AGY_ASKS.join("\r\n")}`);
  };
  const hint = () => root.querySelector<HTMLElement>(".tab-alert");
  const text = () => hint()?.textContent ?? "";
  return { root, pty, writes, draw, ask, hint, text };
}

test("Antigravity's trust question shows a hint that goes once the chat is up", async () => {
  const agy = await agyTab();
  agy.ask();
  await expect.poll(agy.text).toContain(AGY_TRUST_HINT);

  emit(agy.pty.spawned, 0, { state: "idle" });
  await settle();

  expect(agy.hint()).toBeNull();
  expect(agy.writes).toEqual([]);
});

test("the hint goes with the question when the chat reports no state, and a dismissed one stays away", async () => {
  const agy = await agyTab();
  agy.ask();
  await expect.poll(agy.text).toContain(AGY_TRUST_HINT);
  agy.draw("\x1b[2J\x1b[HWelcome");
  await expect.poll(agy.text).toBe("");

  agy.ask();
  await expect.poll(agy.text).toContain(AGY_TRUST_HINT);
  click(agy.hint() ?? agy.root, "Dismiss");
  agy.draw("\x1b[8;1H");
  await new Promise((resolve) => setTimeout(resolve, 1_200));
  expect(agy.hint()).toBeNull();
});

test("the hint goes when No closes Antigravity, and comes back with the next start's question", async () => {
  const agy = await agyTab();
  agy.ask();
  await expect.poll(agy.text).toContain(AGY_TRUST_HINT);

  emit(agy.pty.spawned, 0, { exitCode: 0 });
  await expect.poll(agy.text).toBe("");
  await new Promise((resolve) => setTimeout(resolve, 1_200));
  expect(agy.hint(), "the question is still drawn").toBeNull();

  click(agy.root.querySelector(".exit-bar") ?? agy.root, "Start again");
  await settle();
  agy.ask();
  await expect.poll(agy.text).toContain(AGY_TRUST_HINT);
});
