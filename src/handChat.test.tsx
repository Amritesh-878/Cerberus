import { afterEach, expect, test } from "vitest";

import { backToShell, startedByHand } from "./handChat";
import {
  CHOICES,
  cleanup,
  click,
  emit,
  field,
  open,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
  openSettings,
} from "./harness";
import type { SavedTab, SavedTree } from "./saved";
import { tabFor } from "./tab";
import { addTab, emptyTree } from "./tree";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\alpha`;
const ELSEWHERE = String.raw`C:\code\alpha\server`;

/** One project with a shell tab and a Claude tab, both on "work" (account 1). */
const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    {
      id: 2,
      projectId: 1,
      parentId: null,
      title: "shell",
      program: "powershell",
      cwd: FOLDER,
      account: 1,
    },
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: FOLDER,
      account: 1,
    },
  ],
  nextId: 4,
};

function core(ended: number[] = []) {
  const pty = ptyCore();
  const saves: SavedTree[] = [];
  const writes: string[] = [];
  const reopened: unknown[] = [];
  return {
    pty,
    saves,
    writes,
    reopened,
    core: {
      ...pty.core,
      tree_load: () => ({ tree: TREE, notice: null, ended }),
      tree_save: (args: unknown) => {
        saves.push(field(args, "tree") as SavedTree);
      },
      pty_write: (args: unknown) => {
        writes.push(field(args, "data") as string);
      },
      reopen_as_claude: (args: unknown) => {
        reopened.push(field(args, "tab"));
      },
    },
  };
}

function shows(root: HTMLElement, title: string, icon: "claude" | "shell") {
  return row(root, title).querySelector(`.icon-${icon}`) !== null;
}

function savedTab(saves: SavedTree[], id: number): SavedTab | undefined {
  return saves.at(-1)?.tabs.find((t) => t.id === id);
}

async function shiftEnter(root: HTMLElement, app: { writes: string[] }) {
  app.writes.length = 0;
  root.querySelector(".tab-view.shown .xterm-helper-textarea")?.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Enter",
      code: "Enter",
      keyCode: 13,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    }),
  );
  await settle();
  return app.writes.join("");
}

async function openMenu(root: HTMLElement, title: string): Promise<void> {
  row(root, title).dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
}

function menuItems(root: HTMLElement): string[] {
  return [
    ...root.querySelectorAll<HTMLButtonElement>(".tab-menu [role=menuitem]"),
  ].map((b) => b.textContent.trim());
}

test("a claude started in a shell tab makes it a Claude tab while it runs", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");
  expect(await shiftEnter(root, app)).toBe("\r");

  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: ELSEWHERE, wrapped: false, cli: "claude" },
    { state: "working" },
  );
  await settle();

  expect(shows(root, "shell", "claude")).toBe(true);
  expect(row(root, "shell").querySelector(".mark.working")).not.toBeNull();
  expect(await shiftEnter(root, app)).toBe("\x1b[13;2u");
  expect(root.querySelector(".hand-bar")?.textContent).toContain(
    "Started by hand: messages need a Claude tab.",
  );
  // Nothing to resume yet, so a quit now must find the shell it was.
  expect(savedTab(app.saves, 2)).toMatchObject({
    program: "powershell",
    cwd: FOLDER,
  });

  emit(app.pty.spawned, 0, { chat: "kept" });
  await settle();
  // Saved as a Claude tab in the chat's folder, so a restart resumes that chat.
  expect(savedTab(app.saves, 2)).toMatchObject({
    program: "claude",
    cwd: ELSEWHERE,
    title: "shell",
  });
  expect(app.pty.spawned).toHaveLength(1);
});

test("when it exits with a chat to resume, the tab is a shell whose ended chat is that one", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");

  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: null, wrapped: false, cli: "claude" },
    { state: "idle" },
    { chat: "kept" },
    { chat: "ended", saved: true },
  );
  await settle();

  expect(shows(root, "shell", "shell")).toBe(true);
  expect(root.querySelector(".hand-bar")).toBeNull();
  expect(await shiftEnter(root, app)).toBe("\r");
  expect(savedTab(app.saves, 2)).toMatchObject({
    program: "claude",
    cwd: FOLDER,
  });
  await openMenu(root, "shell");
  expect(menuItems(root)).toEqual([
    "Resume chat",
    "Move the ended chat to personal…",
    "Settings",
  ]);
  expect(app.pty.spawned).toHaveLength(1);
});

test("a chat that never had anything to resume hands the tab back as the shell it was", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");

  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: ELSEWHERE, wrapped: false, cli: "claude" },
    { chat: "ended", saved: false },
  );
  await settle();

  expect(shows(root, "shell", "shell")).toBe(true);
  expect(savedTab(app.saves, 2)).toMatchObject({
    program: "powershell",
    cwd: FOLDER,
  });
  await openMenu(root, "shell");
  expect(root.querySelector(".tab-menu")).toBeNull();
});

test("an ended tab running a new claude by hand goes back to its ended chat if that one saves nothing", async () => {
  const app = core([3]);
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  expect(shows(root, "planner", "shell")).toBe(true);

  emit(app.pty.spawned, 0, {
    chat: "started",
    cwd: null,
    wrapped: false,
    cli: "claude",
  });
  await settle();
  expect(shows(root, "planner", "claude")).toBe(true);
  emit(app.pty.spawned, 0, { chat: "ended", saved: false });
  await settle();

  expect(shows(root, "planner", "shell")).toBe(true);
  await openMenu(root, "planner");
  expect(menuItems(root)[0]).toBe("Resume chat");
});

for (const [own, typed] of [
  ["claude", "agy"],
  ["agy", "claude"],
] as const) {
  test(`an ended ${own} chat's tab is saved as it was while a typed ${typed} has nothing to resume`, async () => {
    const app = core([3]);
    const tree = {
      ...TREE,
      tabs: TREE.tabs.map((t) => (t.id === 3 ? { ...t, program: own } : t)),
    };
    const moved: unknown[] = [];
    const root = await renderApp(
      () => ({ ...SAVED, panel: { ...SAVED.panel, open: true } }),
      {
        ...app.core,
        tree_load: () => ({ tree, notice: null, ended: [3] }),
        tab_env: () => [],
        tab_move_folder: (args: unknown) => {
          moved.push(field(args, "folder"));
        },
        "plugin:dialog|open": () => ELSEWHERE,
        panel_changes: () => ({ kind: "notRepo" }),
        panel_prs: () => [],
        panel_connectors: () => ({ servers: [], unreadable: [] }),
        panel_skills: () => [],
      },
    );
    await open(root, "planner");
    emit(app.pty.spawned, 0, {
      chat: "started",
      cwd: String.raw`C:\other`,
      wrapped: true,
      cli: typed,
    });
    await settle();
    // A rename while it runs saves the tree again.
    click(root, "Edit environment");
    await settle();
    const name = root.querySelector<HTMLInputElement>(".env-dialog input");
    if (!name) throw new Error("no name box");
    name.value = "renamed";
    name.dispatchEvent(new InputEvent("input", { bubbles: true }));
    click(root.querySelector(".env-dialog") ?? root, "Save");
    await settle();
    const was = { title: "renamed", program: own, account: 1 };
    expect(savedTab(app.saves, 3)).toMatchObject({ ...was, cwd: FOLDER });

    // A new main folder stops the typed chat, and the tab's own moves there.
    click(root, "Edit environment");
    await settle();
    click(root.querySelector(".env-dialog") ?? root, "Change…");
    await settle();
    click(root.querySelector(".env-dialog") ?? root, "Save");
    await settle();
    await settle();
    expect(moved).toEqual([ELSEWHERE]);
    expect(savedTab(app.saves, 3)).toMatchObject({ ...was, cwd: ELSEWHERE });
    await openMenu(root, "renamed");
    expect(menuItems(root)).toContain("Resume chat");
  });
}

test("a claude started in an ended tab's shell clears the ended notice", async () => {
  const app = core([3]);
  const root = await renderApp(() => SAVED, {
    ...app.core,
    pty_spawn: (args: unknown) => {
      app.pty.spawned.push(args);
      return { id: app.pty.spawned.length, resume: "ended" };
    },
  });
  await open(root, "planner");
  expect(root.querySelector(".terminal-notice")?.textContent).toBe(
    "The chat ended. Resume chat is in the tab's menu.",
  );

  emit(app.pty.spawned, 0, {
    chat: "started",
    cwd: null,
    wrapped: false,
    cli: "claude",
  });
  await settle();

  expect(root.querySelector(".terminal-notice")).toBeNull();
});

test("Reopen as Claude tab stops the shell, waits for the core, then starts the chat as a Claude tab", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");
  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: ELSEWHERE, wrapped: false, cli: "claude" },
    { state: "idle" },
  );
  await settle();

  click(root.querySelector(".hand-bar") ?? root, "Reopen as Claude tab");
  await settle();

  expect(app.pty.killed).toEqual([1]);
  expect(app.reopened).toEqual([2]);
  expect(app.pty.spawned).toHaveLength(2);
  expect(field(app.pty.spawned[1], "tab")).toBe(2);
  expect(field(field(app.pty.spawned[1], "request"), "program")).toBe(
    CHOICES[0]?.program,
  );
  expect(field(field(app.pty.spawned[1], "request"), "cwd")).toBe(ELSEWHERE);
  expect(root.querySelector(".hand-bar")).toBeNull();
  expect(shows(root, "shell", "claude")).toBe(true);
});

test.each([
  { chat: "working", says: "The chat is still working." },
  { chat: "asking", says: "The chat is waiting for your answer." },
  { tasks: 1, says: "1 background task is still running." },
])(
  "a chat with work under way asks before it is stopped to reopen: $says",
  async ({ says, ...work }) => {
    const app = core();
    const root = await renderApp(() => SAVED, {
      ...app.core,
      tabs_work: () => [
        {
          tab: 2,
          chat: null,
          tasks: 0,
          command: false,
          unchecked: false,
          unseen: false,
          marks: [],
          line: null,
          ...work,
        },
      ],
    });
    await open(root, "shell");
    emit(
      app.pty.spawned,
      0,
      { chat: "started", cwd: null, wrapped: false, cli: "claude" },
      { state: "idle" },
    );
    await settle();
    const bar = () => root.querySelector(".hand-bar") ?? root;

    click(bar(), "Reopen as Claude tab");
    await settle();
    expect(bar().textContent).toContain(`${says} Stop it and reopen?`);
    click(bar(), "Cancel");
    await settle();
    expect(app.pty.killed).toEqual([]);
    click(bar(), "Reopen as Claude tab");
    await settle();
    click(bar(), "Stop and reopen");
    await settle();

    expect(app.pty.killed).toEqual([1]);
    expect(app.reopened).toEqual([2]);
  },
);

test("a reopen the core refuses says why and still starts the tab", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, {
    ...app.core,
    reopen_as_claude: () => {
      throw new Error("the chat is still running; close it first");
    },
  });
  await open(root, "shell");
  emit(app.pty.spawned, 0, {
    chat: "started",
    cwd: null,
    wrapped: false,
    cli: "claude",
  });
  await settle();

  click(root.querySelector(".hand-bar") ?? root, "Reopen as Claude tab");
  await settle();

  expect(root.querySelector(".tab-alert")?.textContent).toContain(
    "Could not reopen as a Claude tab",
  );
  expect(app.pty.spawned).toHaveLength(2);
});

test("a default title follows the tab's program both ways, and a chosen one stays", () => {
  const shell = CHOICES[1];
  if (!shell) throw new Error("no shell choice");
  const account = { id: 1, name: "work", configDir: String.raw`C:\h\.w` };
  const launch = tabFor(shell, { account, cwd: FOLDER });
  if (!launch) throw new Error("no launch");
  const [tree, id] = addTab(
    emptyTree(),
    { projectId: null, parentId: null },
    launch,
  );

  const claude = startedByHand(tree, id, "claude", CHOICES[0], null);
  const back = backToShell(claude, id, launch);

  expect(claude.tabs[0]?.title).toBe("Claude Code · work");
  expect(claude.tabs[0]?.launch.spec.cwd).toBe(FOLDER);
  expect(claude.tabs[0]?.launch.imagePasteKey).toBe("\x1bv");
  expect(back.tabs[0]?.title).toBe("PowerShell · work");
  expect(back.tabs[0]?.launch).toEqual(launch);
});

test("Continue on an ended tab after three resumes that found nothing moves the chat and restarts the tab", async () => {
  const app = core([3]);
  const continued: unknown[] = [];
  const root = await renderApp(
    () => ({ ...SAVED, panel: { ...SAVED.panel, open: true } }),
    {
      ...app.core,
      account_status: () => ({ state: "loggedIn", summary: "Pro" }),
      panel_changes: () => ({ files: [], branch: null }),
      panel_prs: () => [],
      panel_connectors: () => ({ servers: [], unreadable: [] }),
      panel_skills: () => [],
      continue_on_account: (args: unknown) => {
        continued.push(args);
      },
    },
  );
  await open(root, "planner");
  for (let run = 0; run < 3; run++) {
    emit(
      app.pty.spawned,
      0,
      { chat: "started", cwd: null, wrapped: false, cli: "claude" },
      { chat: "ended", saved: false },
    );
    await settle();
  }
  expect(shows(root, "planner", "shell")).toBe(true);

  await openMenu(root, "planner");
  click(
    root.querySelector(".tab-menu") ?? root,
    "Move the ended chat to personal…",
  );
  await settle();
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();

  expect(root.querySelector(".menu-confirm")).toBeNull();
  expect(continued).toEqual([{ tab: 3, account: 0 }]);
  expect(app.pty.killed).toEqual([1]);
  expect(app.pty.spawned).toHaveLength(2);
  expect(shows(root, "planner", "claude")).toBe(true);
});

test("a claude that bypassed the wrapper gets the quiet bar and never a popup, even over a picker", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");
  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: ELSEWHERE, wrapped: false, cli: "claude" },
    { state: "idle" },
  );
  await settle();

  expect(root.querySelector(".hand-bar")).not.toBeNull();
  expect(
    document.querySelector(".sheet-backdrop, .popover-backdrop"),
  ).toBeNull();
  expect(app.reopened).toEqual([]);
});

test("a claude through the wrapper is the tab's own chat, with no bar", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");
  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: ELSEWHERE, wrapped: true, cli: "claude" },
    { state: "working" },
  );
  await settle();

  expect(shows(root, "shell", "claude")).toBe(true);
  expect(row(root, "shell").querySelector(".mark.working")).not.toBeNull();
  expect(root.querySelector(".hand-bar")).toBeNull();
  expect(
    document.querySelector(".sheet-backdrop, .popover-backdrop"),
  ).toBeNull();
});

test("a hand chat's tab moves with its account's removal and keeps no bar", async () => {
  const app = core();
  let profiles = SAVED;
  const moved: unknown[] = [];
  const root = await renderApp(() => profiles, {
    ...app.core,
    continue_on_account: (args: unknown) => {
      moved.push(args);
    },
    remove_account: (args: unknown) => {
      if (field(args, "confirmed") !== true)
        return { kind: "inUse", tabs: ["alpha / shell"] };
      profiles = {
        ...SAVED,
        accounts: SAVED.accounts.filter((a) => a.id !== 1),
        retired: SAVED.accounts.filter((a) => a.id === 1),
        revision: 1,
      };
      return { kind: "removed", profiles };
    },
  });
  await open(root, "shell");
  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: ELSEWHERE, wrapped: false, cli: "claude" },
    { chat: "kept" },
  );
  await settle();
  expect(root.querySelector(".hand-bar")).not.toBeNull();

  openSettings(root);
  await settle();
  const work = [...root.querySelectorAll<HTMLElement>(".accounts li")].find(
    (li) => li.querySelector("strong")?.textContent === "work",
  );
  click(work ?? root, "Remove");
  await settle();
  click(root.querySelector(".row-confirm") ?? root, "Move and remove work");
  await settle();
  await settle();
  await open(root, "shell");

  // Both chats on work were copied to personal, the hand-started one first, and each tab started again there.
  expect(moved).toEqual([
    { tab: 2, account: 0 },
    { tab: 3, account: 0 },
  ]);
  expect(field(app.pty.spawned.at(-1), "account")).toBe(0);
  // The bar about the old run went with it.
  expect(root.querySelector(".removed-note")).toBeNull();
  expect(root.querySelector(".hand-bar")).toBeNull();
});
