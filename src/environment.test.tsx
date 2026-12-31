import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import type { TabWork } from "./closing";
import { addDirCommand, planFolders } from "./environment";
import {
  button,
  cleanup,
  click,
  emit,
  field,
  open,
  press,
  pressAndRelease,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import type { SavedTree } from "./saved";

afterEach(cleanup);

const ALPHA = String.raw`C:\code\alpha`;
const PLANS = String.raw`C:\code\plans`;
const BETA = String.raw`C:\code\beta`;

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: ALPHA }],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: ALPHA,
      account: 1,
      dirs: [],
    },
    {
      id: 4,
      projectId: 1,
      parentId: null,
      title: "shell",
      program: "powershell",
      cwd: ALPHA,
      account: 1,
      dirs: [],
    },
  ],
  nextId: 5,
};

const PROFILES: Profiles = {
  ...SAVED,
  panel: { ...SAVED.panel, open: true },
};

/** A core whose pickers answer `picks` in turn and whose environment calls are recorded. */
function envCore(
  picks: string[],
  options: {
    refuseEnv?: string;
    holdMove?: (release: () => void) => void;
  } = {},
) {
  const pty = ptyCore();
  const writes: string[] = [];
  const saves: SavedTree[] = [];
  const calls: { cmd: string; args: unknown }[] = [];
  const record = (cmd: string, answer: (args: unknown) => unknown) => ({
    [cmd]: (args: unknown) => {
      calls.push({ cmd, args });
      return answer(args);
    },
  });
  return {
    pty,
    writes,
    saves,
    calls,
    core: {
      ...pty.core,
      "plugin:dialog|open": () => picks.shift() ?? null,
      tree_load: () => ({ tree: TREE, notice: null, ended: [] }),
      tree_save: (args: unknown) => {
        saves.push(field(args, "tree") as SavedTree);
      },
      pty_write: (args: unknown) => {
        writes.push(String(field(args, "data")));
      },
      panel_changes: () => ({ kind: "notRepo" }),
      panel_connectors: () => ({ servers: [], unreadable: [] }),
      panel_skills: () => [],
      ...record("tab_env", () => ["API_URL"]),
      ...record("tab_set_env", (args) => {
        if (options.refuseEnv) throw new Error(options.refuseEnv);
        return field(args, "edits");
      }),
      ...record("tab_move_folder", () =>
        options.holdMove
          ? new Promise<null>((resolve) => {
              options.holdMove?.(() => {
                resolve(null);
              });
            })
          : null,
      ),
    },
  };
}

function dialog(): HTMLElement {
  const found = document.querySelector<HTMLElement>(".env-dialog");
  if (!found) throw new Error("no dialog");
  return found;
}

function input(label: string): HTMLInputElement {
  const found =
    dialog().querySelector<HTMLInputElement>(`input[aria-label="${label}"]`) ??
    dialog().querySelector<HTMLInputElement>(".field input");
  if (!found) throw new Error(`no ${label} input`);
  return found;
}

function type(el: HTMLInputElement, text: string): void {
  el.value = text;
  el.dispatchEvent(new InputEvent("input", { bubbles: true }));
}

async function editEnvironment(root: HTMLElement, tab: string): Promise<void> {
  await open(root, tab);
  click(root, "Edit environment");
  await settle();
}

const lastSave = (saves: SavedTree[], id: number) =>
  saves.at(-1)?.tabs.find((t) => t.id === id);

/** Types into the shown pane as a key would, so the chat's input holds text. */
function typeKey(root: HTMLElement, key: string): void {
  const area = root.querySelector<HTMLTextAreaElement>(
    ".xterm-helper-textarea",
  );
  if (!area) throw new Error("no terminal");
  const keyCode = key === "Enter" ? 13 : key.toUpperCase().charCodeAt(0);
  area.dispatchEvent(
    new KeyboardEvent("keydown", {
      key,
      keyCode,
      bubbles: true,
      cancelable: true,
    }),
  );
}

const SENT_PLANS = `\x1b[200~/add-dir ${PLANS}\x1b[201~\r`;

test("adding a folder saves it and sends /add-dir once the chat is idle", async () => {
  const env = envCore([PLANS]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");

  type(input("Name"), "planner with plans");
  click(dialog(), "Add folder…");
  await settle();
  expect(dialog().textContent).toContain("plans");
  expect(dialog().textContent).toContain(
    "Sent as /add-dir once the chat is idle.",
  );
  click(dialog(), "Save");
  await settle();

  expect(document.querySelector(".env-dialog")).toBeNull();
  expect(lastSave(env.saves, 3)).toMatchObject({
    title: "planner with plans",
    cwd: ALPHA,
    dirs: [PLANS],
  });
  expect(env.writes, "not before the chat says it is idle").toEqual([]);
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([SENT_PLANS]);
  expect(root.querySelector(".tab-alert")?.textContent).toContain(
    `Added ${PLANS} to the chat`,
  );
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes, "sent once").toEqual([SENT_PLANS]);
});

test("/add-dir waits while the chat works or its input holds text, and goes at the next idle after", async () => {
  const env = envCore([PLANS]);
  const root = await renderApp(() => PROFILES, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "working" });
  await settle();
  click(root, "Edit environment");
  await settle();
  click(dialog(), "Add folder…");
  await settle();
  click(dialog(), "Save");
  await settle();
  expect(env.writes, "working").toEqual([]);

  typeKey(root, "h");
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes, "his text is still in the input").toEqual(["h"]);

  typeKey(root, "Enter");
  emit(env.pty.spawned, 0, { state: "working" });
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual(["h", "\r", SENT_PLANS]);
});

/** Saves a folder to the shown tab. */
async function addFolder(root: HTMLElement): Promise<void> {
  click(root, "Edit environment");
  await settle();
  click(dialog(), "Add folder…");
  await settle();
  click(dialog(), "Save");
  await settle();
}

test("/add-dir never sends a message that the core typed into the chat", async () => {
  const env = envCore([PLANS]);
  const answers: unknown[] = [];
  const root = await renderApp(() => PROFILES, {
    ...env.core,
    agy_looked: (args: unknown) => {
      answers.push(args);
    },
  });
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();

  await emitEvent("core-types", { id: 9, tab: 3 });
  await settle();
  await emitEvent("core-typed", { tab: 3, typed: true });
  await addFolder(root);
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes, "the message is still in the input").toEqual([]);
  expect(answers).toEqual([{ id: 9, found: "draft" }]);

  typeKey(root, "Enter");
  emit(env.pty.spawned, 0, { state: "working" });
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual(["\r", SENT_PLANS]);
});

test("an Enter before the core's message is there doesn't let a folder send it", async () => {
  const env = envCore([PLANS]);
  const root = await renderApp(() => PROFILES, env.core);
  await open(root, "planner");
  await emitEvent("core-types", { id: 9, tab: 3 });
  await settle();

  typeKey(root, "Enter");
  await addFolder(root);
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes, "it can come at any moment").toEqual(["\r"]);
  await emitEvent("core-typed", { tab: 3, typed: true });
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes, "it is there").toEqual(["\r"]);

  typeKey(root, "Enter");
  emit(env.pty.spawned, 0, { state: "working" });
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual(["\r", "\r", SENT_PLANS]);
});

test("a message the core didn't type after all holds no folder back, but the user's own words do", async () => {
  const env = envCore([PLANS, BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await open(root, "planner");
  const notTyped = async (meanwhile?: string) => {
    await emitEvent("core-types", { id: 9, tab: 3 });
    await settle();
    if (meanwhile) typeKey(root, meanwhile);
    await emitEvent("core-typed", { tab: 3, typed: false });
    await addFolder(root);
    emit(env.pty.spawned, 0, { state: "idle" });
    await settle();
  };

  await notTyped();
  expect(env.writes).toEqual([SENT_PLANS]);
  await notTyped("h");
  expect(env.writes).toEqual([SENT_PLANS, "h"]);
});

test("a folder added while the core was about to type goes as soon as it didn't", async () => {
  const env = envCore([PLANS]);
  const root = await renderApp(() => PROFILES, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" });
  await emitEvent("core-types", { id: 9, tab: 3 });
  await settle();
  await addFolder(root);
  expect(env.writes).toEqual([]);

  await emitEvent("core-typed", { tab: 3, typed: false });
  await settle();
  expect(env.writes).toEqual([SENT_PLANS]);
});

test("the core may type only once an /add-dir under way is written", async () => {
  const env = envCore([PLANS]);
  const answers: unknown[] = [];
  let written = () => {};
  const root = await renderApp(() => PROFILES, {
    ...env.core,
    pty_write: () =>
      new Promise<void>((resolve) => {
        written = resolve;
      }),
    agy_looked: (args: unknown) => {
      answers.push(args);
    },
  });
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  await addFolder(root);

  await emitEvent("core-types", { id: 9, tab: 3 });
  await settle();
  expect(answers).toEqual([]);
  written();
  await settle();
  expect(answers).toEqual([{ id: 9, found: "draft" }]);
});

test("a tab with no pane never holds the core up", async () => {
  const answers: unknown[] = [];
  await renderApp(() => PROFILES, {
    ...envCore([]).core,
    agy_looked: (args: unknown) => {
      answers.push(args);
    },
  });
  await emitEvent("core-types", { id: 9, tab: 99 });
  await settle();
  expect(answers).toEqual([{ id: 9, found: "draft" }]);
});

test("a folder saved right after one was sent waits for the chat's next idle report", async () => {
  const env = envCore([PLANS, BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  for (let save = 0; save < 2; save++) {
    click(root, "Edit environment");
    await settle();
    click(dialog(), "Add folder…");
    await settle();
    click(dialog(), "Save");
    await settle();
  }
  expect(env.writes, "the chat may still be adding the first").toEqual([
    SENT_PLANS,
  ]);

  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([SENT_PLANS, SENT_PLANS.replace(PLANS, BETA)]);
});

test("folders added in two saves while the chat works each reach it, one per idle, in order", async () => {
  const env = envCore([PLANS, BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "working" });
  await settle();
  for (let save = 0; save < 2; save++) {
    click(root, "Edit environment");
    await settle();
    click(dialog(), "Add folder…");
    await settle();
    click(dialog(), "Save");
    await settle();
  }
  expect(env.writes, "working").toEqual([]);

  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([SENT_PLANS]);
  emit(env.pty.spawned, 0, { state: "working" }, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([SENT_PLANS, SENT_PLANS.replace(PLANS, BETA)]);
});

test("adding two folders says the first is sent and the rest wait for a restart", async () => {
  const env = envCore([PLANS, BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");

  click(dialog(), "Add folder…");
  await settle();
  click(dialog(), "Add folder…");
  await settle();

  expect(dialog().textContent).toContain(
    "The first is sent as /add-dir once the chat is idle. The rest apply on the next start.",
  );
  expect(env.calls.map((c) => c.cmd)).not.toContain("tab_move_folder");
  // No restart: the chat keeps running in the one pane it had.
  expect(env.pty.spawned).toHaveLength(1);
});

test("a later start passes the saved folders with the spawn request", async () => {
  const env = envCore([PLANS, BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");
  click(dialog(), "Add folder…");
  await settle();
  click(dialog(), "Save");
  await settle();

  click(root, "Edit environment");
  await settle();
  env.calls.length = 0;
  click(dialog(), "Change…");
  await settle();
  click(dialog(), "Save");
  await settle();
  await settle();

  const spawn = env.pty.spawned.at(-1);
  expect(field(field(spawn, "request"), "dirs")).toEqual([PLANS]);
});

test("a restart passes saved folders as --add-dir and types nothing, even one still queued", async () => {
  const env = envCore([PLANS]);
  const root = await renderApp(() => PROFILES, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "working" });
  await settle();
  click(root, "Edit environment");
  await settle();
  click(dialog(), "Add folder…");
  await settle();
  click(dialog(), "Save");
  await settle();
  expect(env.writes, "queued while the chat works").toEqual([]);

  emit(env.pty.spawned, 0, { exitCode: 1 });
  await settle();
  click(root.querySelector(".exit-bar") ?? root, "Start again");
  await settle();
  await settle();
  emit(env.pty.spawned, 1, { state: "idle" });
  await settle();

  expect(field(field(env.pty.spawned.at(-1), "request"), "dirs")).toEqual([
    PLANS,
  ]);
  expect(env.writes).toEqual([]);
});

test("a new main folder restarts the tab there after the core carries the chat", async () => {
  const env = envCore([BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");

  click(dialog(), "Change…");
  await settle();
  expect(dialog().textContent).toContain("restarts there and resumes the chat");
  click(dialog(), "Save");
  await settle();
  await settle();

  const moved = env.calls.filter((c) => c.cmd === "tab_move_folder");
  expect(
    moved.map((c) => [field(c.args, "tab"), field(c.args, "folder")]),
  ).toEqual([[3, BETA]]);
  expect(env.pty.killed).toEqual([1]);
  expect(env.pty.spawned).toHaveLength(2);
  expect(field(field(env.pty.spawned[1], "request"), "cwd")).toBe(BETA);
  expect(field(env.pty.spawned[1], "tab")).toBe(3);
  expect(lastSave(env.saves, 3)?.cwd).toBe(BETA);
});

const IDLE_WORK: TabWork = {
  tab: 3,
  chat: null,
  tasks: 0,
  command: false,
  unchecked: false,
  unseen: false,
  marks: [],
  line: null,
};

test("a server the core sees asks before the chat moves, with live cards off too", async () => {
  const env = envCore([BETA]);
  const root = await renderApp(() => PROFILES, {
    ...env.core,
    tabs_work: () => [{ ...IDLE_WORK, tasks: 1, unseen: true }],
  });
  await editEnvironment(root, "planner");

  click(dialog(), "Change…");
  await settle();
  click(dialog(), "Save");
  await settle();

  expect(dialog().textContent).toContain("1 background task is still running.");
  expect(env.calls.some((c) => c.cmd === "tab_move_folder")).toBe(false);
});

test("a tab the core can't read asks before it moves", async () => {
  const env = envCore([BETA]);
  const root = await renderApp(() => PROFILES, {
    ...env.core,
    tabs_work: () => {
      throw new Error("no answer");
    },
  });
  await editEnvironment(root, "planner");

  click(dialog(), "Change…");
  await settle();
  click(dialog(), "Save");
  await settle();

  expect(dialog().textContent).toContain("couldn't check what is running");
  expect(env.calls.some((c) => c.cmd === "tab_move_folder")).toBe(false);
});

test.each([
  ["working", "The chat is still working."],
  ["asking", "The chat is waiting for your answer."],
] as const)(
  "a chat that is %s asks before it moves, and Back leaves it running",
  async (chat, says) => {
    const env = envCore([BETA]);
    const root = await renderApp(() => PROFILES, {
      ...env.core,
      tabs_work: () => [{ ...IDLE_WORK, chat }],
    });
    await editEnvironment(root, "planner");

    click(dialog(), "Change…");
    await settle();
    click(dialog(), "Save");
    await settle();

    expect(dialog().textContent).toContain(says);
    click(dialog(), "Back");
    await settle();
    expect(env.calls.map((c) => c.cmd)).not.toContain("tab_move_folder");
    expect(env.pty.killed).toEqual([]);

    click(dialog(), "Save");
    await settle();
    click(dialog(), "Restart");
    await settle();
    await settle();
    expect(env.calls.map((c) => c.cmd)).toContain("tab_move_folder");
    expect(field(field(env.pty.spawned.at(-1), "request"), "cwd")).toBe(BETA);
  },
);

test("a shell tab just restarts in the new folder and types nothing", async () => {
  const env = envCore([BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "shell");

  click(dialog(), "Change…");
  await settle();
  expect(dialog().textContent).toContain("restarts there.");
  expect(dialog().textContent).not.toContain("resumes");
  click(dialog(), "Save");
  await settle();
  await settle();

  expect(env.writes).toEqual([]);
  expect(field(field(env.pty.spawned.at(-1), "request"), "cwd")).toBe(BETA);
});

test("variables are sent as edits, shown by name only, and a refusal changes nothing", async () => {
  const env = envCore([], {
    refuseEnv: "CLAUDE_CONFIG_DIR is set by Cerberus",
  });
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");

  expect(dialog().textContent).toContain("API_URL");
  expect(dialog().textContent).toContain("value hidden");
  expect(dialog().textContent).toContain("plain text");
  type(input("Name"), "renamed");
  type(input("Variable name"), "CLAUDE_CONFIG_DIR");
  type(input("Variable value"), "secret-value");
  click(dialog(), "Add");
  click(dialog(), "Remove API_URL");
  // Typed but not added: Save takes it too.
  type(input("Variable name"), "MODE");
  type(input("Variable value"), "fast");
  await settle();
  const before = env.saves.length;
  click(dialog(), "Save");
  await settle();

  const sent = env.calls.find((c) => c.cmd === "tab_set_env");
  expect(field(sent?.args, "edits")).toEqual([
    { name: "API_URL", value: null },
    { name: "CLAUDE_CONFIG_DIR", value: "secret-value" },
    { name: "MODE", value: "fast" },
  ]);
  expect(dialog().textContent).toContain("set by Cerberus");
  expect(env.saves.length).toBe(before);
  expect(JSON.stringify(env.saves)).not.toContain("secret-value");
  expect(button(root, "Edit environment")).toBeTruthy();
});

test("the folder plan and the typed command", () => {
  expect(
    planFolders(
      { cwd: ALPHA, dirs: [PLANS, BETA] },
      { cwd: ALPHA, dirs: [BETA, "C:\\new"] },
    ),
  ).toEqual({ restart: false, added: ["C:\\new"], removed: [PLANS] });
  expect(
    planFolders({ cwd: ALPHA, dirs: [] }, { cwd: BETA, dirs: [] }).restart,
  ).toBe(true);
  expect(addDirCommand("C:\\a\r\nb\u001b")).toBe("/add-dir C:\\ab");
});

test("the dialog stays open while a folder move is pending, so no second move can start", async () => {
  let release: (() => void) | undefined;
  const env = envCore([BETA], {
    holdMove: (go) => {
      release = go;
    },
  });
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");
  click(dialog(), "Change…");
  await settle();
  click(dialog(), "Save");
  await settle();

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  click(dialog(), "Close");
  await settle();
  expect(document.querySelector(".env-dialog")).not.toBeNull();
  expect(env.pty.spawned).toHaveLength(1);

  release?.();
  await settle();
  await settle();
  expect(document.querySelector(".env-dialog")).toBeNull();
  expect(env.calls.filter((c) => c.cmd === "tab_move_folder")).toHaveLength(1);
  expect(field(field(env.pty.spawned.at(-1), "request"), "cwd")).toBe(BETA);
});

test("app shortcuts do nothing while the dialog is open, so its tab cannot close behind it", async () => {
  const env = envCore([]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");

  press("W", { ctrlKey: true, shiftKey: true });
  press("w", { metaKey: true });
  await settle();

  expect(document.querySelector(".env-dialog")).not.toBeNull();
  expect(root.textContent).toContain("planner");
  expect(env.pty.killed).toEqual([]);
});

test("a text selection that ends on the backdrop keeps the dialog, and a click on it with edits asks first", async () => {
  const env = envCore([BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");
  const backdrop = document.querySelector(".sheet-backdrop") ?? root;
  type(input("Name"), "renamed");

  pressAndRelease(input("Name"), backdrop);
  await settle();
  expect(document.querySelector(".env-dialog")).not.toBeNull();
  expect(document.querySelector(".discard-ask")).toBeNull();

  pressAndRelease(backdrop, backdrop);
  await settle();
  expect(document.querySelector(".discard-ask")?.textContent).toContain(
    "Discard your changes?",
  );
  click(dialog(), "Keep editing");
  await settle();
  expect(input("Name").value).toBe("renamed");

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  await settle();
  click(dialog(), "Discard");
  await settle();
  expect(document.querySelector(".env-dialog")).toBeNull();
  expect(env.calls.filter((c) => c.cmd === "tab_set_env")).toEqual([]);
});

test("with nothing changed, Escape and the backdrop close the dialog at once", async () => {
  const env = envCore([BETA]);
  const root = await renderApp(() => PROFILES, env.core);
  await editEnvironment(root, "planner");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  await settle();
  expect(document.querySelector(".env-dialog")).toBeNull();

  await editEnvironment(root, "planner");
  const backdrop = document.querySelector(".sheet-backdrop") ?? root;
  pressAndRelease(backdrop, backdrop);
  await settle();
  expect(document.querySelector(".env-dialog")).toBeNull();
});

test("a 17th extra folder is refused where it is added, with the limit, and other changes still save", async () => {
  const full = Array.from(
    { length: 16 },
    (_, i) => String.raw`C:\code\extra` + String(i),
  );
  const env = envCore([PLANS]);
  const root = await renderApp(() => PROFILES, {
    ...env.core,
    tree_load: () => ({
      tree: {
        ...TREE,
        tabs: TREE.tabs.map((t) => ({ ...t, dirs: full })),
      },
      notice: null,
      ended: [],
    }),
  });
  await editEnvironment(root, "planner");

  type(input("Name"), "renamed");
  click(dialog(), "Add folder…");
  await settle();

  expect(dialog().querySelector(".error")?.textContent).toBe(
    "A tab can have 16 extra folders. Remove one first.",
  );
  click(dialog(), "Save");
  await settle();
  expect(lastSave(env.saves, 3)).toMatchObject({
    title: "renamed",
    dirs: full,
  });
});

test("Tab stays inside the close question with Edit environment open below it", async () => {
  const root = await renderApp(() => PROFILES, envCore([]).core);
  await editEnvironment(root, "planner");
  const work = [
    {
      tab: 2,
      chat: "working",
      tasks: 0,
      command: false,
      unchecked: false,
      unseen: false,
      marks: [],
      line: null,
    },
  ];
  await emitEvent("window-close", {
    check: 1,
    work,
    services: [],
  });
  await settle();
  const end = button(root, "End and close");
  end.focus();

  end.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Tab",
      bubbles: true,
      cancelable: true,
    }),
  );

  expect(dialog()).toBeTruthy();
  // The test page moves no focus by itself, so any move here is the dialog pulling it out.
  expect(document.activeElement).toBe(end);
});
