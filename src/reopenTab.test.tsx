import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import { closedFrom, createClosedTabs, withClosed } from "./closedTabs";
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
function closing(profiles: () => Profiles = () => SAVED, tree = TREE) {
  const pty = ptyCore();
  const calls: { cmd: string; args: unknown }[] = [];
  const core = {
    pty,
    calls,
    of: (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    openIn: null as number | null,
    /** The closed tabs the core was last told can come back. */
    keeps: () => field(core.of("tree_save").at(-1), "closed"),
    refuseSave: (tree: string): boolean => tree === "",
    back: (): unknown => ({ kind: "here", ended: false }),
    start: (more: Record<string, (args: unknown) => unknown> = {}) =>
      renderApp(profiles, {
        ...pty.core,
        ...more,
        tree_load: () => ({ tree, notice: null, ended: [] }),
        tree_save: (args) => {
          if (core.refuseSave(JSON.stringify(field(args, "tree"))))
            throw new Error("the tabs file is busy");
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

test("tabs and a project go at once and can come back while their programs still shut down", async () => {
  const core = closing();
  const ending: unknown[] = [];
  const root = await core.start({
    pty_kill: (args) => {
      ending.push(field(args, "id"));
      return new Promise(() => undefined);
    },
  });
  await close(root, "shell");
  expect(sidebarTitles(root)).toEqual([
    "planner",
    "  coder",
    "  helper",
    "site",
  ]);

  await reopen();
  expect(core.of("tab_bring_back")).toEqual([{ closed: 6, tab: 8 }]);
  expect(sidebarTitles(root)).toEqual(ALL);

  await open(root, "planner");
  await removeProject(root, "alpha");
  expect(sidebarTitles(root)).toEqual(["site"]);
  await close(root, "site");
  expect(sidebarTitles(root)).toEqual([]);
  expect(ending).toHaveLength(4);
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
  const saves: unknown[] = [];
  const tree = structuredClone(TREE);
  tree.tabs.push(tab(9, 2, "gone", { program: "codex", account: null }));
  tree.nextId = 10;
  const root = await renderApp(() => SAVED, {
    ...core.pty.core,
    tree_load: () => ({ tree, notice: null, ended: [] }),
    tree_save: (args) => {
      saves.push(args);
    },
  });
  await close(root, "gone");
  expect(field(saves.at(-1), "closed")).toEqual([9]);

  await reopen();

  expect(popup(root)).toContain('"gone" ran codex, which is not installed.');
  // At once, so its variables and its list don't wait for the next change.
  expect(field(saves.at(-1), "closed")).toEqual([]);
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

/** Closes the coder and presses the key, and leaves the core's answer to the test. */
async function pending(core: ReturnType<typeof closing>) {
  const root = await core.start();
  await close(root, "coder");
  let give: (value: unknown) => void = () => undefined;
  let fail: (error: Error) => void = () => undefined;
  core.back = () =>
    new Promise((resolve, reject) => {
      give = resolve;
      fail = reject;
    });
  await reopen();
  return {
    root,
    give: async (value: unknown) => {
      give(value);
      await settleAll();
    },
    fail: async () => {
      fail(new Error("its program is still closing"));
      await settleAll();
    },
  };
}

test("a new tab the core couldn't save takes nothing, goes, and comes back at the next press", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "coder");
  const left = sidebarTitles(root);
  core.refuseSave = (tree) => tree.includes('"id":8');

  await reopen();

  expect(popup(root)).toContain("the tabs file is busy");
  expect(core.of("tab_bring_back")).toEqual([]);
  expect(sidebarTitles(root)).toEqual(left);
  expect(core.keeps()).toEqual([4]);
  click(root, "Close");
  await settle();
  core.refuseSave = () => false;
  await reopen();
  expect(core.of("tab_bring_back")).toEqual([{ closed: 4, tab: 9 }]);
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("a close the core couldn't save is saved again before the tab comes back", async () => {
  const core = closing();
  const root = await core.start();
  core.refuseSave = () => true;
  await close(root, "coder");
  await reopen();
  expect(popup(root)).toContain("the tabs file is busy");
  click(root, "Close");
  await settle();

  core.refuseSave = () => false;
  await reopen();

  const order = core.calls.map((c) => c.cmd);
  expect(order.indexOf("tree_save")).toBeLessThan(
    order.indexOf("closed_tab_open_in"),
  );
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("nothing starts or edits the tab while its chat and variables are on their way", async () => {
  const core = closing(() => ({
    ...SAVED,
    panel: { ...SAVED.panel, open: true },
  }));
  const { root, give } = await pending(core);
  const before = core.pty.spawned.length;

  click(root, "Edit environment");
  await settle();
  expect(root.querySelector('[aria-modal="true"]')).toBeNull();
  const lists = () =>
    root.querySelector<HTMLElement>('[data-card="checklist"]');
  expect(lists()?.textContent).toContain("Bringing the tab back");
  expect(lists()?.querySelector("input")).toBeNull();
  row(root, "coder").dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true }),
  );
  await settle();
  const moves = [
    ...root.querySelectorAll<HTMLButtonElement>(".tab-menu button"),
  ].filter((b) => b.textContent.startsWith("Move to"));
  expect(moves.length).toBeGreaterThan(0);
  expect(moves.every((b) => b.disabled)).toBe(true);
  press("Escape");
  expect(core.pty.spawned).toHaveLength(before);

  await give({ kind: "here", ended: false });
  expect(core.pty.spawned).toHaveLength(before + 1);
  expect(lists()?.querySelector("input")).toBeInstanceOf(HTMLInputElement);
  click(root, "Edit environment");
  await settle();
  expect(root.querySelector('[aria-modal="true"]')).not.toBeNull();
});

test("a tab closed again before it failed to come back is one closed tab, not two", async () => {
  const core = closing();
  const { root, fail } = await pending(core);
  press("W", { ctrlKey: true, shiftKey: true });
  await settleAll();
  const left = sidebarTitles(root);
  await fail();
  expect(popup(root)).toContain("still closing");
  click(root, "Close");
  await settle();
  expect(core.keeps()).toEqual([4]);

  core.back = () => ({ kind: "here", ended: false });
  await reopen();
  await reopen();

  expect(sidebarTitles(root)).toEqual(ALL);
  expect(left).not.toContain("  coder");
});

test("a tab closed again before it came back can come back once more", async () => {
  const core = closing();
  const { root, give } = await pending(core);
  press("W", { ctrlKey: true, shiftKey: true });
  await settleAll();
  await give({ kind: "here", ended: false });
  expect(core.keeps()).toEqual([8]);

  core.back = () => ({ kind: "here", ended: false });
  await reopen();

  expect(core.of("tab_bring_back").at(-1)).toEqual({ closed: 8, tab: 9 });
  expect(sidebarTitles(root)).toEqual(ALL);
});

test("a project removed while its tab was coming back takes it along, without a word", async () => {
  const core = closing();
  const { root, fail } = await pending(core);
  await removeProject(root, "alpha");

  await fail();

  expect(popup(root)).toBeUndefined();
  expect(core.keeps()).toEqual([]);
});

test("why it failed waits until the search opened meanwhile is closed", async () => {
  const core = closing();
  const { root, fail } = await pending(core);
  press("F", { ctrlKey: true, shiftKey: true });
  await settle();
  expect(root.querySelector(".find-chat")).not.toBeNull();

  await fail();
  expect(popup(root)).toBeUndefined();
  // The same key must not close the notice it uncovers.
  press("Escape");
  await settleAll();

  expect(root.querySelector(".find-chat")).toBeNull();
  expect(popup(root)).toContain("still closing");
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
  expect(core.keeps()).toEqual([7]);

  await reopen();
  expect(sidebarTitles(root)).toEqual(["site"]);
  await reopen();

  expect(sidebarTitles(root)).toEqual(["site"]);
  expect(core.keeps()).toEqual([]);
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

test("one that couldn't come back keeps its turn, and its place among the last 10", () => {
  const tree = fromSaved(
    {
      ...TREE,
      tabs: Array.from({ length: 13 }, (_, i) =>
        tab(i + 10, 1, `t${String(i)}`),
      ),
      nextId: 40,
    },
    SAVED,
    [],
  );
  const closed = createClosedTabs();
  const add = (...ids: number[]) => {
    for (const id of ids) closed.add(closedFrom(tree, id));
  };
  add(10, 11);
  const failed = closed.take();
  if (!failed) throw new Error("nothing to take");
  add(12);
  closed.putBack(failed);
  closed.done(11);
  expect(closed.ids()).toEqual([10, 11, 12]);

  const last = closed.take();
  if (!last) throw new Error("nothing to take");
  add(13, 14, 15, 16, 17, 18, 19, 20, 21, 22);
  closed.putBack(last);
  closed.done(12);

  expect(closed.ids()).toEqual([13, 14, 15, 16, 17, 18, 19, 20, 21, 22]);
});

test("redo stays redo in a text field when the user gave its keys to something else", async () => {
  const core = closing(() => ({
    ...SAVED,
    shortcuts: { findChat: ["Ctrl+Shift+Z"] },
  }));
  const root = await core.start();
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
  await settle();
  expect(redo.defaultPrevented).toBe(false);
  expect(root.querySelector(".find-chat")).toBeNull();

  press("Z", { ctrlKey: true, shiftKey: true });
  await settle();
  expect(root.querySelector(".find-chat")).not.toBeNull();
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

test("a chat typed in a shell just before it closed comes back as that chat's tab, in its folder", async () => {
  const core = closing();
  const root = await core.start();
  await close(root, "shell");
  const cwd = String.raw`C:\code\typed`;
  core.back = () => ({
    kind: "here",
    ended: false,
    typed: { cli: "claude", cwd },
  });

  await reopen();

  expect(activeTitle(root)).toBe("shell");
  expect(row(root, "shell").querySelector(".icon-claude")).not.toBeNull();
  expect(field(core.pty.spawned.at(-1), "request")).toMatchObject({
    program: String.raw`C:\bin\claude.exe`,
    cwd,
  });
  const saved = JSON.stringify(field(core.of("tree_save").at(-1), "tree"));
  expect(saved).toContain(JSON.stringify(cwd));
});

test("a closed tab counts only the neighbours that are still in its project", () => {
  const programs: never[] = [];
  const tree = fromSaved(TREE, SAVED, programs);
  const [planner, shell] = [3, 6];
  const closed = closedFrom(
    { ...tree, tabs: tree.tabs.filter((t) => t.parentId === null) },
    planner,
  );
  if (!closed) throw new Error("not closed");
  const extra = tab(9, 1, "last");
  const now = fromSaved(
    {
      ...TREE,
      // The shell went to the other project since, which stands first here.
      tabs: [tab(shell, 2, "shell"), tab(7, 2, "site"), extra],
      nextId: 10,
    },
    SAVED,
    programs,
  );

  const made = withClosed(
    now,
    { ...closed, after: [shell, extra.id] },
    SAVED,
    programs,
  );

  expect(made?.[0].tabs.map((t) => t.id)).toEqual([shell, 7, 10, extra.id]);
});

test("the tabs of a planner whose chat is open elsewhere come back under that tab", async () => {
  for (const late of [false, true]) {
    const core = closing(undefined, {
      ...TREE,
      tabs: TREE.tabs.map((t) =>
        t.id === 6 ? tab(6, 1, "second planner") : t,
      ),
    });
    const root = await core.start();
    await close(root, "helper");
    await close(root, "coder");
    await close(root, "planner");
    if (late) core.back = () => ({ kind: "openIn", tab: 6 });
    else core.openIn = 6;
    await reopen();
    expect(activeTitle(root)).toBe("second planner");

    core.openIn = null;
    core.back = () => ({ kind: "here", ended: false });
    await reopen();

    expect(sidebarTitles(root), `late: ${String(late)}`).toEqual([
      "second planner",
      "  coder",
      "site",
    ]);
    await cleanup();
  }
});

test("no task starts from a planner that is still coming back", async () => {
  const core = closing(() => ({
    ...SAVED,
    panel: { ...SAVED.panel, open: true },
  }));
  const root = await core.start();
  await close(root, "site");
  let give: (value: unknown) => void = () => undefined;
  core.back = () =>
    new Promise((resolve) => {
      give = resolve;
    });
  await reopen();
  const starts = (within: ParentNode) =>
    [...within.querySelectorAll("button")].find((b) =>
      b.textContent.includes("Start a task"),
    );

  const inPanel = starts(root);
  expect(inPanel).toBeDefined();
  inPanel?.click();
  await settle();
  expect(root.querySelector('[aria-modal="true"]')).toBeNull();
  root.querySelector<HTMLButtonElement>(".account-pill")?.click();
  await settle();
  const menu = root.querySelector(".tab-menu");
  expect(menu && starts(menu)?.disabled).toBe(true);
  press("Escape");

  give({ kind: "here", ended: false });
  await settleAll();
  starts(root)?.click();
  await settle();
  expect(root.querySelector('[aria-modal="true"]')).not.toBeNull();
});
