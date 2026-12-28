import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import { closedFrom, createClosedTabs } from "./closedTabs";
import {
  activeTitle,
  cleanup,
  click,
  field,
  open,
  openSettings,
  press,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
  sidebarTitles,
} from "./harness";
import { bindingsFor, shortcutFor, shortcutSheet } from "./keys";
import { fromSaved, type SavedTab, type SavedTree } from "./saved";

afterEach(cleanup);

function tab(
  id: number,
  projectId: number,
  title: string,
  extra: Partial<SavedTab> = {},
): SavedTab {
  return {
    id,
    projectId,
    parentId: null,
    title,
    program: "claude",
    cwd: String.raw`C:\code\p${String(projectId)}`,
    account: 1,
    ...extra,
  };
}

const TREE: SavedTree = {
  projects: [
    { id: 1, name: "alpha", folder: String.raw`C:\code\p1` },
    { id: 2, name: "beta", folder: String.raw`C:\code\p2` },
  ],
  tabs: [
    tab(3, 1, "planner"),
    tab(4, 1, "coder", {
      parentId: 3,
      account: 0,
      dirs: [String.raw`C:\docs`],
    }),
    tab(5, 1, "helper", { parentId: 3 }),
    tab(6, 1, "shell", { program: "powershell" }),
    tab(7, 2, "site"),
  ],
  nextId: 8,
};
const ALL = ["planner", "  coder", "  helper", "shell", "site"];

/** A core that notes each call in order, and answers a bring back as `back` says. */
function closing(profiles: () => Profiles = () => SAVED) {
  const pty = ptyCore();
  const calls: { cmd: string; args: unknown }[] = [];
  const core = {
    pty,
    calls,
    of: (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    openIn: null as number | null,
    back: (): unknown => ({ kind: "here", ended: false }),
    start: (more: Record<string, (args: unknown) => unknown> = {}) =>
      renderApp(profiles, {
        ...pty.core,
        ...more,
        tree_load: () => ({ tree: TREE, notice: null, ended: [] }),
        tree_save: (args) => {
          calls.push({ cmd: "tree_save", args });
        },
        closed_tab_open_in: (args) => {
          calls.push({ cmd: "closed_tab_open_in", args });
          return core.openIn;
        },
        tab_bring_back: (args) => {
          calls.push({ cmd: "tab_bring_back", args });
          return core.back();
        },
      }),
  };
  return core;
}

async function settleAll(): Promise<void> {
  for (let i = 0; i < 6; i += 1) await settle();
}

async function close(root: HTMLElement, title: string): Promise<void> {
  await open(root, title);
  press("W", { ctrlKey: true, shiftKey: true });
  await settleAll();
}

async function reopen(): Promise<void> {
  press("Z", { ctrlKey: true, shiftKey: true });
  await settleAll();
}

async function removeProject(root: HTMLElement, name: string): Promise<void> {
  click(root, `Remove ${name}`);
  await settleAll();
  click(root, "Remove");
  await settleAll();
}

const popup = (root: HTMLElement) =>
  root.querySelector(".notice-popup")?.textContent;

test("the last closed tab comes back as it was, in its place, then the one before", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "shell");
  await close(root, "coder");
  expect(sidebarTitles(root)).toEqual(["planner", "  helper", "site"]);

  await reopen();

  expect(sidebarTitles(root)).toEqual([
    "planner",
    "  coder",
    "  helper",
    "site",
  ]);
  expect(activeTitle(root)).toBe("coder");
  const spawn = core.pty.spawned.at(-1);
  expect(field(spawn, "account")).toBe(0);
  expect(field(spawn, "request")).toMatchObject({
    program: String.raw`C:\bin\claude.exe`,
    cwd: String.raw`C:\code\p1`,
    dirs: [String.raw`C:\docs`],
  });

  await reopen();
  expect(sidebarTitles(root)).toEqual(ALL);
  expect(activeTitle(root)).toBe("shell");
});

test("it has a new id, and starts only once the core gave it its chat", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "coder");
  const before = core.pty.spawned.length;
  let give: (value: unknown) => void = () => undefined;
  core.back = () =>
    new Promise((resolve) => {
      give = resolve;
    });

  await reopen();

  expect(core.of("tab_bring_back")).toEqual([{ closed: 4, tab: 8 }]);
  expect(activeTitle(root)).toBe("coder");
  expect(core.pty.spawned).toHaveLength(before);
  // The core had the new tab first, and still knew the closed one then.
  const saved = core.calls.slice(0, -1).at(-1);
  expect(saved?.cmd).toBe("tree_save");
  expect(field(saved?.args, "closed")).toEqual([4]);
  expect(JSON.stringify(field(saved?.args, "tree"))).toContain('"id":8');

  give({ kind: "here", ended: false });
  await settleAll();
  expect(core.pty.spawned).toHaveLength(before + 1);
  expect(field(core.pty.spawned.at(-1), "tab")).toBe(8);
});

test("a chat that had ended comes back as its shell, with Resume chat", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "coder");
  core.back = () => ({ kind: "here", ended: true });

  await reopen();

  row(root, "coder").dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true }),
  );
  await settle();
  expect(root.textContent).toContain("Resume chat");
});

test("a chat open in another tab is gone to, and no second tab stays", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "coder");
  await close(root, "helper");
  const left = sidebarTitles(root);

  core.openIn = 7;
  await reopen();
  expect(activeTitle(root)).toBe("site");
  expect(core.of("tab_bring_back")).toEqual([]);

  // Opened there only after the first look.
  core.openIn = null;
  await open(root, "shell");
  core.back = () => ({ kind: "openIn", tab: 7 });
  const before = core.pty.spawned.length;
  await reopen();
  expect(activeTitle(root)).toBe("site");
  expect(sidebarTitles(root)).toEqual(left);
  expect(core.pty.spawned).toHaveLength(before);
});

test("a tab whose account or program is gone says so, and the next press takes the one before", async () => {
  let profiles = SAVED;
  const core = closing(() => profiles);
  const root = await core.start({
    remove_account: () => {
      profiles = {
        ...SAVED,
        accounts: SAVED.accounts.filter((a) => a.id !== 0),
        retired: SAVED.accounts.filter((a) => a.id === 0),
        revision: SAVED.revision + 1,
      };
      return { kind: "removed", profiles };
    },
  });
  await close(root, "site");
  await close(root, "coder");
  openSettings(root);
  await settle();
  const personal = [...root.querySelectorAll(".accounts li")].find(
    (li) => li.querySelector("strong")?.textContent === "personal",
  );
  click(personal ?? root, "Remove");
  await settleAll();
  expect(profiles.accounts).toHaveLength(1);

  await reopen();
  expect(popup(root)).toContain('"coder" was on an account that is gone.');
  expect(sidebarTitles(root)).not.toContain("  coder");
  click(root, "Close");
  await settle();

  await reopen();
  expect(popup(root)).toBeUndefined();
  expect(activeTitle(root)).toBe("site");
});

test("a program that is not installed any more is named", async () => {
  const core = closing();
  const tree = structuredClone(TREE);
  tree.tabs.push(tab(9, 2, "gone", { program: "codex", account: null }));
  tree.nextId = 10;
  const root = await renderApp(() => SAVED, {
    ...core.pty.core,
    tree_load: () => ({ tree, notice: null, ended: [] }),
  });
  await close(root, "gone");

  await reopen();

  expect(popup(root)).toContain('"gone" ran codex, which is not installed.');
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("a program still closing keeps the tab for the next press", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "coder");
  const left = sidebarTitles(root);
  core.back = () => Promise.reject(new Error("its program is still closing"));

  await reopen();
  expect(popup(root)).toContain("still closing");
  expect(sidebarTitles(root)).toEqual(left);
  click(root, "Close");
  await settle();

  core.back = () => ({ kind: "here", ended: false });
  await reopen();
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("two quick presses bring a planner back and then its tab under it", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "coder");
  await close(root, "helper");
  await close(root, "planner");

  press("Z", { ctrlKey: true, shiftKey: true });
  press("Z", { ctrlKey: true, shiftKey: true });
  await settleAll();
  await settleAll();

  expect(sidebarTitles(root)).toEqual(["planner", "  helper", "shell", "site"]);
  // A held key repeats, and brings back nothing more.
  press("Z", { ctrlKey: true, shiftKey: true, repeat: true });
  await settleAll();
  expect(sidebarTitles(root)).not.toContain("  coder");
});

test("a deleted project takes its closed tabs along, and the tabs it closed don't count", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "coder");
  await close(root, "site");
  await removeProject(root, "alpha");
  expect(sidebarTitles(root)).toEqual([]);

  await reopen();
  expect(sidebarTitles(root)).toEqual(["site"]);
  await reopen();

  expect(sidebarTitles(root)).toEqual(["site"]);
  expect(field(core.of("tree_save").at(-1), "closed")).toEqual([7]);
});

test("with no closed tab the key does nothing, and in a text field it stays redo", async () => {
  const core = closing();
  const root = await core.start();
  await reopen();
  expect(core.calls.filter((c) => c.cmd !== "tree_save")).toEqual([]);

  await close(root, "coder");
  const input = document.createElement("input");
  root.append(input);
  const redo = new KeyboardEvent("keydown", {
    key: "Z",
    ctrlKey: true,
    shiftKey: true,
    bubbles: true,
    cancelable: true,
  });
  input.dispatchEvent(redo);
  await settleAll();
  expect(redo.defaultPrevented).toBe(false);
  expect(sidebarTitles(root)).not.toContain("  coder");
});

test("the last 10 are kept, and none of them has more than its place in the saved tree", () => {
  const profiles = SAVED;
  const tree = fromSaved(
    {
      ...TREE,
      tabs: Array.from({ length: 12 }, (_, i) =>
        tab(i + 10, 1, `t${String(i)}`),
      ),
      nextId: 40,
    },
    profiles,
    [],
  );
  const closed = createClosedTabs();
  for (const t of tree.tabs) closed.add(closedFrom(tree, t.id));

  expect(closed.ids()).toEqual([12, 13, 14, 15, 16, 17, 18, 19, 20, 21]);
  expect(closed.take()?.tab.title).toBe("t11");
  expect(closed.ids()).toContain(21);
  closed.done(21);
  expect(closed.ids()).not.toContain(21);
});

test("a setup tab is no closed tab", () => {
  const tree = fromSaved(TREE, SAVED, []);
  const [first] = tree.tabs;
  if (!first) throw new Error("no tab");
  const setup = { ...tree, tabs: [{ ...first, projectId: null }] };

  expect(closedFrom(setup, first.id)).toBeUndefined();
});

test("the keys are listed, and keys the user gave to something else stay there", () => {
  const z = { key: "Z", ctrlKey: true, shiftKey: true, altKey: false };
  const t = { key: "T", metaKey: true, shiftKey: true, altKey: false };
  expect(shortcutFor({ ...z, metaKey: false }, "other")).toBe("reopenTab");
  expect(shortcutFor({ ...z, metaKey: false }, "linux")).toBe("reopenTab");
  expect(shortcutFor({ ...t, ctrlKey: false }, "mac")).toBe("reopenTab");
  const listed = shortcutSheet("other")[0]?.rows.map((r) => r.does);
  expect(listed).toContain("Reopen closed tab");

  const mine = bindingsFor({ findChat: ["Ctrl+Shift+Z"] }, "other");

  expect(mine.find((b) => b.shortcut === "reopenTab")?.keys).toBe("");
  expect(shortcutFor({ ...z, metaKey: false }, "other", mine)).toBe("findChat");
});
