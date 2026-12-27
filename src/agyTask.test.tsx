import { afterEach, expect, test } from "vitest";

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
  sidebarTitles,
} from "./harness";
import type { ProgramChoice } from "./pty";
import type { SavedTab, SavedTree } from "./saved";
import type { ProjectTasks } from "./tree";

afterEach(cleanup);

const CODE = String.raw`C:\p\code`;
const WORKTREE = String.raw`C:\p\code-task-025`;
const TASK = String.raw`C:\p\plans\tasks\task-025.md`;
const HANDOFF = String.raw`C:\p\plans\completed\task-025.md`;
const TITLE = "TASK-025 · Start a task";
const PROMPT = "Read AGENTS.md.\nThen do {task_id}.";
const PASTED = `\x1b[200~${PROMPT}\x1b[201~`;
const LINE = `TASK-025 handoff is ready: ${HANDOFF}.`;

const [CLAUDE] = CHOICES;
const AGY: ProgramChoice = {
  ...(CLAUDE as ProgramChoice),
  id: "agy",
  label: "Antigravity CLI",
  program: String.raw`C:\agy\agy.exe`,
  imagePasteKey: null,
};

const PLANNER: SavedTab = {
  id: 3,
  projectId: 1,
  parentId: null,
  title: "planner",
  program: "claude",
  cwd: CODE,
  account: 1,
};

const BY_HAND: SavedTab = {
  ...PLANNER,
  id: 4,
  parentId: 3,
  title: TITLE,
  program: "agy",
  account: null,
};

const CODER: SavedTab = {
  ...BY_HAND,
  handoff: { taskId: "TASK-025", file: HANDOFF, since: 1, state: "working" },
};

function agyCore(
  options: {
    installed?: boolean;
    tasks?: ProjectTasks;
    tabs?: SavedTab[];
    worktreeFails?: string;
    written?: boolean;
    pick?: string;
  } = {},
) {
  const pty = ptyCore();
  const writes: { id: unknown; data: string }[] = [];
  const saves: SavedTree[] = [];
  const offers: unknown[] = [];
  const project = { id: 1, name: "code", folder: CODE };
  return {
    pty,
    writes,
    offers,
    saved: () => saves.at(-1),
    core: {
      ...pty.core,
      list_programs: () =>
        options.installed === false
          ? [...CHOICES, { ...AGY, program: null }]
          : [...CHOICES, AGY],
      tree_load: () => ({
        tree: {
          projects: [
            options.tasks ? { ...project, tasks: options.tasks } : project,
          ],
          tabs: options.tabs ?? [PLANNER],
          nextId: 9,
        },
        notice: null,
        ended: [],
      }),
      tree_save: (args: unknown) => {
        saves.push(field(args, "tree") as SavedTree);
      },
      pty_write: (args: unknown) => {
        writes.push({
          id: field(args, "id"),
          data: String(field(args, "data")),
        });
      },
      panel_changes: () => ({ kind: "notRepo" }),
      panel_connectors: () => ({ servers: [], unreadable: [] }),
      panel_skills: () => [],
      panel_agy_plugins: () => [],
      panel_agy_servers: () => [],
      "plugin:dialog|open": () => options.pick ?? null,
      task_folder: () => String.raw`C:\p\plans\tasks`,
      task_files: () => [
        { path: TASK, id: "TASK-025", heading: null, modifiedMs: 1 },
      ],
      task_default_prompt: () => PROMPT,
      task_worktree_defaults: () => ({
        folder: WORKTREE,
        branch: "feat/task-025",
      }),
      task_branches: () => ({ default: "main", names: ["main"] }),
      task_worktree: () => {
        if (options.worktreeFails) throw new Error(options.worktreeFails);
        return null;
      },
      task_plan: (args: unknown) => {
        const worktree = field(field(args, "request"), "worktree") as
          [string, string] | null;
        return {
          title: TITLE,
          prompt: PROMPT,
          cwd: worktree?.[0] ?? CODE,
          dirs: worktree ? [CODE] : [],
          taskId: "TASK-025",
          handoffFile: HANDOFF,
        };
      },
      handoff_written: () => options.written ?? false,
      handoff_message: (args: unknown) => ({
        taskId: "TASK-025",
        text: `TASK-025 handoff is ready: ${String(field(args, "file"))}.`,
      }),
      handoff_offer: (args: unknown) => {
        offers.push(args);
        return 1;
      },
    },
  };
}

function dialog(): HTMLElement {
  const found = document.querySelector<HTMLElement>(".task-dialog");
  if (!found) throw new Error("no task dialog");
  return found;
}

const headings = () =>
  [...dialog().querySelectorAll("h3")].map((h) => h.textContent);

const pressed = () =>
  [...dialog().querySelectorAll('.choices button[aria-pressed="true"]')].map(
    (b) => b.textContent.trim(),
  );

const PANEL_OPEN = { ...SAVED, panel: { ...SAVED.panel, open: true } };

const panel = (root: HTMLElement) => root.querySelector(".panel") ?? root;

async function startTask(root: HTMLElement, from = "planner"): Promise<void> {
  await open(root, from);
  click(panel(root), "Start a task…");
  await settle();
  await settle();
}

async function press(label: string): Promise<void> {
  click(dialog(), label);
  await settle();
  await settle();
}

test("the dialog is as before while Antigravity CLI isn't installed", async () => {
  const root = await renderApp(
    () => PANEL_OPEN,
    agyCore({ installed: false }).core,
  );
  await startTask(root);

  expect(headings()).toEqual(["Task file", "Account", "Folder"]);
});

test("the dialog asks who does it, Claude Code first, and hides Account for Antigravity CLI", async () => {
  const root = await renderApp(() => PANEL_OPEN, agyCore().core);
  await startTask(root);
  expect(headings()).toEqual(["Task file", "Who does it", "Account", "Folder"]);
  expect(pressed()).toEqual(["Claude Code", "work", "code"]);

  await press("Antigravity CLI");
  expect(headings()).toEqual(["Task file", "Who does it", "Folder"]);
  expect(pressed()).toEqual(["Antigravity CLI", "code"]);
});

test("an Antigravity coder opens under the planner with the whole prompt typed at its first idle, never sent", async () => {
  const env = agyCore({
    tasks: { folder: null, prompt: null, account: 0 },
  });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await startTask(root);
  await press("Antigravity CLI");
  await press("Open");

  expect(sidebarTitles(root)).toEqual(["planner", `  ${TITLE}`]);
  const coder = env.pty.spawned.at(-1);
  expect(field(coder, "account")).toBeNull();
  expect(field(coder, "request")).toMatchObject({
    program: AGY.program,
    args: AGY.args,
    cwd: CODE,
    dirs: [],
  });
  // The trust question for a new folder shows while `agy` has said nothing.
  expect(env.writes).toEqual([]);

  emit(env.pty.spawned, env.pty.spawned.length - 1, { state: "idle" });
  await settle();
  expect(env.writes.map((w) => w.data)).toEqual([PASTED]);
  expect(env.saved()?.tabs.at(-1)).toMatchObject({
    program: "agy",
    account: null,
    parentId: 3,
    handoff: { taskId: "TASK-025", file: HANDOFF, state: "working" },
  });
  expect(env.saved()?.projects[0]?.tasks).toMatchObject({
    program: "agy",
    account: 0,
  });
});

test("an Antigravity coder in a new worktree gets the project folder too", async () => {
  const env = agyCore();
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await startTask(root);
  await press("Antigravity CLI");
  await press("New worktree");
  await press("Open");

  expect(field(env.pty.spawned.at(-1), "request")).toMatchObject({
    program: AGY.program,
    cwd: WORKTREE,
    dirs: [CODE],
  });
});

test("a worktree git refuses opens no Antigravity tab and remembers nothing", async () => {
  const env = agyCore({ worktreeFails: "fatal: already exists" });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await startTask(root);
  const before = env.pty.spawned.length;
  await press("Antigravity CLI");
  await press("New worktree");
  await press("Open");

  expect(dialog().querySelector('[role="alert"]')?.textContent).toContain(
    "fatal: already exists",
  );
  expect(sidebarTitles(root)).toEqual(["planner"]);
  expect(env.pty.spawned).toHaveLength(before);
  expect(env.saved()?.projects[0]?.tasks?.program).toBeUndefined();
});

test("a project keeps its choice, and going back to Claude Code is kept too", async () => {
  const env = agyCore({
    tasks: { folder: null, prompt: null, account: null, program: "agy" },
  });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await startTask(root);
  expect(pressed()).toEqual(["Antigravity CLI", "code"]);

  await press("Claude Code");
  await press("Open");
  expect(field(env.pty.spawned.at(-1), "account")).toBe(1);
  expect(env.saved()?.projects[0]?.tasks?.program).toBe("claude");
});

test("a remembered Antigravity CLI that is gone falls back to Claude Code, and is kept for its return", async () => {
  const env = agyCore({
    installed: false,
    tasks: { folder: null, prompt: null, account: null, program: "agy" },
  });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await startTask(root);
  expect(headings()).toEqual(["Task file", "Account", "Folder"]);

  await press("Open");
  expect(field(env.pty.spawned.at(-1), "request")).toMatchObject({
    program: CLAUDE?.program,
  });
  expect(env.saved()?.projects[0]?.tasks?.program).toBe("agy");
});

test("an Antigravity coder starts the next task under its planner; one with no planner can't", async () => {
  const shell = { ...PLANNER, id: 6, title: "shell", program: "powershell" };
  const alone = { ...CODER, id: 5, parentId: 6, title: "alone" };
  const root = await renderApp(
    () => PANEL_OPEN,
    agyCore({ tabs: [PLANNER, CODER, shell, alone] }).core,
  );
  await open(root, "alone");
  expect(panel(root).textContent).not.toContain("Start a task…");

  await startTask(root, TITLE);
  await press("Open");
  expect(sidebarTitles(root)).toEqual([
    "planner",
    `  ${TITLE}`,
    `  ${TITLE}`,
    "shell",
    "  alone",
  ]);
});

test.each([0, 1])(
  "an Antigravity coder's handoff is typed into a planner on account %i, unsent and with no popup",
  async (account) => {
    const env = agyCore({
      tabs: [{ ...PLANNER, account }, CODER],
      written: true,
    });
    const root = await renderApp(() => PANEL_OPEN, env.core);
    await open(root, "planner");
    emit(env.pty.spawned, 0, { state: "idle" });
    await open(root, TITLE);
    emit(env.pty.spawned, 1, { state: "working" }, { state: "idle" });
    await settle();
    expect(root.querySelector(".handoff-line")?.textContent).toBe(
      "TASK-025 · handoff ready · Send",
    );

    click(root, "Handoff ready · Send to planner");
    await settle();
    await settle();

    expect(env.writes).toEqual([{ id: 1, data: `\x1b[200~${LINE}\x1b[201~` }]);
    expect(env.offers).toEqual([]);
    expect(env.saved()?.tabs.find((t) => t.id === 4)?.handoff?.state).toBe(
      "sent",
    );
  },
);

test("an Antigravity coder opened by hand sends a handoff it chooses", async () => {
  const env = agyCore({ tabs: [PLANNER, BY_HAND], pick: HANDOFF });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" });
  await open(root, TITLE);

  row(root, TITLE).dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
  click(root.querySelector(".tab-menu") ?? root, "Send handoff…");
  await settle();
  await settle();
  await settle();

  expect(env.writes).toEqual([{ id: 1, data: `\x1b[200~${LINE}\x1b[201~` }]);
  expect(env.offers).toEqual([]);
});

const AGY_PLANNER: SavedTab = { ...PLANNER, program: "agy", account: null };

async function openMenu(root: HTMLElement, title: string): Promise<void> {
  row(root, title).dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
}

test.each(["Claude Code", "Antigravity CLI"])(
  "an Antigravity planner's menu starts a task on %s, under it",
  async (who) => {
    const env = agyCore({ tabs: [AGY_PLANNER] });
    const root = await renderApp(() => PANEL_OPEN, env.core);
    await openMenu(root, "planner");
    click(root.querySelector(".tab-menu") ?? root, "Start a task…");
    await settle();
    await settle();
    expect(root.querySelector(".tab-menu")).toBeNull();
    // The planner has no account to pass on, so the dialog starts on the one new tabs use.
    expect(pressed()).toEqual(["Claude Code", "work", "code"]);

    await press(who);
    await press("Open");
    expect(sidebarTitles(root)).toEqual(["planner", `  ${TITLE}`]);
    const onClaude = who === "Claude Code";
    expect(env.saved()?.tabs.at(-1)).toMatchObject({
      program: onClaude ? "claude" : "agy",
      account: onClaude ? 1 : null,
      parentId: 3,
    });
  },
);

test("an Antigravity planner's panel starts a task too, and a Claude tab's row menu is as before", async () => {
  const claude = { ...PLANNER, id: 5, title: "claude planner" };
  const root = await renderApp(
    () => PANEL_OPEN,
    agyCore({ tabs: [AGY_PLANNER, claude] }).core,
  );
  await startTask(root);
  expect(headings()).toContain("Task file");
  await press("Cancel");

  await openMenu(root, "claude planner");
  const menu = root.querySelector(".tab-menu");
  expect(menu).not.toBeNull();
  expect(menu?.textContent).not.toContain("Start a task…");
});

test.each([
  { on: "Claude Code", account: 0, coder: { program: "claude", account: 0 } },
  { on: "Claude Code", account: 1, coder: { program: "claude", account: 1 } },
  { on: "Antigravity CLI", account: null, coder: {} },
])(
  "a $on coder's handoff (account $account) is typed into an Antigravity planner, unsent and with no popup",
  async ({ coder }) => {
    const env = agyCore({
      tabs: [AGY_PLANNER, { ...CODER, ...coder }],
      written: true,
    });
    const root = await renderApp(() => PANEL_OPEN, env.core);
    await open(root, "planner");
    emit(env.pty.spawned, 0, { state: "idle" });
    await open(root, TITLE);
    emit(env.pty.spawned, 1, { state: "working" }, { state: "idle" });
    await settle();

    click(root, "Handoff ready · Send to planner");
    await settle();
    await settle();
    expect(env.writes).toEqual([{ id: 1, data: `\x1b[200~${LINE}\x1b[201~` }]);
    expect(env.offers).toEqual([]);
  },
);

test.each(["working", "asking"] as const)(
  "an Antigravity planner that is %s gets the line only once its turn ends",
  async (state) => {
    const env = agyCore({ tabs: [AGY_PLANNER, CODER], written: true });
    const root = await renderApp(() => PANEL_OPEN, env.core);
    await open(root, "planner");
    emit(env.pty.spawned, 0, { state: "idle" }, { state });
    await open(root, TITLE);
    click(root, "Handoff ready · Send to planner");
    await settle();
    await settle();
    // Its subagents finish and wake it, which is still the same turn.
    emit(env.pty.spawned, 0, { state: "working" });
    await settle();
    expect(env.writes).toEqual([]);

    emit(env.pty.spawned, 0, { state: "idle" });
    await settle();
    expect(env.writes).toEqual([{ id: 1, data: `\x1b[200~${LINE}\x1b[201~` }]);
    expect(env.offers).toEqual([]);
  },
);

test("New tab places a tab under an Antigravity planner, and closing it moves that tab up", async () => {
  const env = agyCore({ tabs: [AGY_PLANNER] });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  root.querySelector<HTMLButtonElement>('[data-new-tab="1"]')?.click();
  await settle();
  click(root, "Under planner");
  root.querySelector<HTMLButtonElement>('[aria-label="Claude Code"]')?.click();
  await settle();
  expect(sidebarTitles(root)).toEqual(["planner", "  Claude Code · work"]);
  expect(env.saved()?.tabs.at(-1)?.parentId).toBe(3);

  row(root, "planner")
    .querySelector<HTMLButtonElement>('[aria-label^="Close"]')
    ?.click();
  await settle();
  expect(sidebarTitles(root)).toEqual(["Claude Code · work"]);
  expect(env.saved()?.tabs).toMatchObject([{ parentId: null }]);
});

test.each(["claude", "agy"])(
  "a shell whose typed %s ends unsaved keeps the sub-tab it got meanwhile, saved too",
  async (cli) => {
    const shell = { ...PLANNER, title: "shell", program: "powershell" };
    const env = agyCore({ tabs: [shell] });
    const root = await renderApp(() => PANEL_OPEN, env.core);
    await open(root, "shell");
    emit(env.pty.spawned, 0, {
      chat: "started",
      cwd: CODE,
      wrapped: true,
      cli,
    });
    await settle();
    await startTask(root, "shell");
    await press("Open");
    emit(env.pty.spawned, 0, { chat: "ended", saved: false });
    await settle();

    expect(sidebarTitles(root)).toEqual(["shell", `  ${TITLE}`]);
    expect(env.saved()?.tabs).toMatchObject([
      { id: 3, program: "powershell", parentId: null },
      { program: "claude", parentId: 3 },
    ]);
  },
);

const OTHER = String.raw`C:\p\plans\completed\task-026.md`;
const SECOND: SavedTab = {
  ...CODER,
  id: 5,
  title: "second",
  handoff: { taskId: "TASK-026", file: OTHER, since: 1, state: "working" },
};

const pasted = (text: string) => `\x1b[200~${text}\x1b[201~`;

test.each([
  { program: "claude", account: 1 },
  { program: "agy", account: null },
])(
  "a second handoff starts on its own line in a $program planner's input, and never with Enter",
  async (on) => {
    const env = agyCore({
      tabs: [{ ...PLANNER, ...on }, CODER, SECOND],
      written: true,
    });
    const root = await renderApp(() => PANEL_OPEN, env.core);
    await open(root, "planner");
    emit(env.pty.spawned, 0, { state: "idle" });
    for (const title of [TITLE, "second"]) {
      await open(root, title);
      click(root, "Handoff ready · Send to planner");
      await settle();
      await settle();
    }

    expect(env.writes.map((w) => w.data)).toEqual([
      pasted(LINE),
      pasted(`\nTASK-025 handoff is ready: ${OTHER}.`),
    ]);
    expect(env.writes.some((w) => w.data.includes("\r"))).toBe(false);
  },
);

test("a waiting handoff goes under a draft left in the planner's input", async () => {
  const env = agyCore({
    tabs: [AGY_PLANNER, CODER, SECOND],
    written: true,
  });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" });
  await open(root, TITLE);
  click(root, "Handoff ready · Send to planner");
  await settle();
  await settle();
  emit(env.pty.spawned, 0, { state: "working" });
  await open(root, "second");
  click(root, "Handoff ready · Send to planner");
  await settle();
  await settle();
  expect(env.writes).toHaveLength(1);

  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes.at(-1)?.data).toBe(
    pasted(`\nTASK-025 handoff is ready: ${OTHER}.`),
  );
});

test.each(["claude", "agy"])(
  "a planner back to being a shell after an unsaved %s is offered no handoff",
  async (cli) => {
    const shell = { ...PLANNER, title: "shell", program: "powershell" };
    const env = agyCore({ tabs: [shell, CODER], written: true });
    const root = await renderApp(() => PANEL_OPEN, env.core);
    const started = { chat: "started", cwd: CODE, wrapped: true, cli };
    await open(root, "shell");
    emit(env.pty.spawned, 0, started, { state: "idle" });
    await open(root, TITLE);
    expect(root.querySelector(".handoff-ready")).not.toBeNull();

    emit(env.pty.spawned, 0, { chat: "ended", saved: false });
    await settle();
    expect(root.querySelector(".handoff-ready")).toBeNull();
    expect(root.querySelector(".handoff-line")?.textContent).toBe(
      "TASK-025 · handoff ready",
    );

    // A new chat there has drawn nothing yet, so its line waits for its own first idle.
    emit(env.pty.spawned, 0, started);
    await settle();
    click(root, "Handoff ready · Send to planner");
    await settle();
    await settle();
    expect(env.writes).toEqual([]);
    emit(env.pty.spawned, 0, { state: "idle" });
    await settle();
    expect(env.writes).toEqual([{ id: 1, data: pasted(LINE) }]);
  },
);

test("a planner that becomes a shell while the line is made gets nothing, and the handoff stays ready", async () => {
  const shell = { ...PLANNER, title: "shell", program: "powershell" };
  const env = agyCore({ tabs: [shell, CODER], written: true });
  let release: () => void = () => undefined;
  const root = await renderApp(() => PANEL_OPEN, {
    ...env.core,
    handoff_message: () =>
      new Promise((resolve) => {
        release = () => {
          resolve({ taskId: "TASK-025", text: LINE });
        };
      }),
  });
  await open(root, "shell");
  emit(
    env.pty.spawned,
    0,
    { chat: "started", cwd: CODE, wrapped: true, cli: "agy" },
    { state: "idle" },
  );
  await open(root, TITLE);
  click(root, "Handoff ready · Send to planner");
  await settle();
  emit(env.pty.spawned, 0, { chat: "ended", saved: false });
  release();
  await settle();
  await settle();

  expect(env.writes).toEqual([]);
  expect(env.offers).toEqual([]);
  expect(env.saved()?.tabs.find((t) => t.id === 4)?.handoff?.state).toBe(
    "ready",
  );
  expect(document.querySelector("[role='alertdialog']")?.textContent).toContain(
    "The planner tab has no chat to send it to",
  );
});

test("a planner whose chat ended can still be resumed, so its handoff waits there", async () => {
  const env = agyCore({ tabs: [AGY_PLANNER, CODER], written: true });
  const root = await renderApp(() => PANEL_OPEN, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" }, { exitCode: 0, ended: true });
  await settle();
  await open(root, TITLE);
  click(root, "Handoff ready · Send to planner");
  await settle();
  await settle();
  expect(env.writes).toEqual([]);
  expect(env.saved()?.tabs.find((t) => t.id === 4)?.handoff?.state).toBe(
    "ready",
  );
  expect(root.querySelector(".handoff-line")?.textContent).toBe(
    "TASK-025 · waiting for the planner",
  );
});
