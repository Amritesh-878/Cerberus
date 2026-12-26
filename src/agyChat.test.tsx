import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import {
  activeTitle,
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
  openSettings,
} from "./harness";
import type { ProgramChoice } from "./pty";
import type { SavedTab, SavedTree } from "./saved";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\p1`;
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

function tab(id: number, title: string, program: string): SavedTab {
  return {
    id,
    projectId: 1,
    parentId: null,
    title,
    program,
    cwd: FOLDER,
    account: program === "agy" ? null : 1,
  };
}

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    tab(2, "Antigravity CLI", "agy"),
    tab(3, "named", "agy"),
    tab(4, "PowerShell · work", "powershell"),
  ],
  nextId: 5,
};

async function app(
  options: {
    ended?: number[];
    hasChat?: boolean;
    lookUp?: () => boolean | Promise<boolean>;
    resume?: string;
    panel?: boolean;
    tree?: SavedTree;
    profiles?: () => Profiles;
    removeAccount?: (confirmed: boolean) => unknown;
  } = {},
) {
  const pty = ptyCore();
  const saves: SavedTree[] = [];
  const profiles = {
    ...SAVED,
    panel: { ...SAVED.panel, open: options.panel ?? false },
  };
  const root = await renderApp(options.profiles ?? (() => profiles), {
    remove_account: (args) =>
      options.removeAccount?.(field(args, "confirmed") === true),
    ...pty.core,
    pty_spawn: (args) => ({
      ...pty.core.pty_spawn(args),
      resume: options.resume ?? "new",
    }),
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({
      tree: options.tree ?? TREE,
      notice: null,
      ended: options.ended ?? [],
    }),
    tree_save: (args) => {
      saves.push(field(args, "tree") as SavedTree);
    },
    tab_has_chat: () => options.lookUp?.() ?? options.hasChat ?? false,
    tab_env: () => [],
    panel_changes: () => ({ kind: "notRepo" }),
    panel_connectors: () => ({ servers: [], unreadable: [] }),
    panel_skills: () => [],
  });
  return { root, saves, spawned: pty.spawned };
}

const up = (title: string | null) => ({ agy: "up", title });

test("a tab with its default name shows its chat's title, which is never saved", async () => {
  const { root, saves, spawned } = await app();
  await open(root, "Antigravity CLI");

  emit(spawned, 0, up("Fix the parser"));
  await settle();
  expect(activeTitle(root)).toBe("Fix the parser");
  expect(root.querySelector(".crumb-title")?.textContent).toBe(
    "Fix the parser",
  );
  expect(JSON.stringify(saves)).not.toContain("Fix the parser");

  // `/clear` starts a chat with no title yet.
  emit(spawned, 0, up(null));
  await settle();
  expect(activeTitle(root)).toBe("Antigravity CLI");
});

test("a name the user gave stays whatever the chat is called", async () => {
  const { root, spawned } = await app();
  await open(root, "named");

  emit(spawned, 0, up("Fix the parser"));
  await settle();

  expect(sidebarTitles(root)).toContain("named");
  expect(sidebarTitles(root)).not.toContain("Fix the parser");
});

function menuItems(root: HTMLElement): string[] {
  return [
    ...root.querySelectorAll<HTMLButtonElement>(".tab-menu [role=menuitem]"),
  ].map((b) => b.textContent.trim());
}

test("an ended Antigravity chat leaves a shell whose menu offers Resume chat", async () => {
  const { root, spawned } = await app();
  await open(root, "named");

  emit(spawned, 0, up(null), { exitCode: 0, ended: true });
  await settle();
  expect(spawned).toHaveLength(2);
  expect(row(root, "named").querySelector(".icon-shell")).not.toBeNull();

  row(root, "named").dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
  expect(menuItems(root)).toContain("Resume chat");
  click(root.querySelector(".tab-menu") as HTMLElement, "Resume chat");
  await settle();
  expect(spawned).toHaveLength(3);
  expect(row(root, "named").querySelector(".icon-agy")).not.toBeNull();
});

function bar(root: HTMLElement): HTMLElement {
  const found = root.querySelector<HTMLElement>(".exit-bar");
  if (!found) throw new Error("no exit bar");
  return found;
}

test("Continue last chat is offered only to a tab with no chat of its own", async () => {
  const own = await app({ hasChat: true });
  await open(own.root, "named");
  emit(own.spawned, 0, { exitCode: 1 });
  await settle();
  expect(bar(own.root).textContent).not.toContain("Continue last chat");
  await cleanup();

  const none = await app();
  await open(none.root, "named");
  emit(none.spawned, 0, { exitCode: 1 });
  await settle();
  expect(bar(none.root).textContent).toContain("Continue last chat");
});

test("a continued chat that another tab runs names that tab and can show it", async () => {
  const { root, spawned } = await app();
  await open(root, "named");

  emit(spawned, 0, { agy: "openIn", tab: 2 }, { exitCode: 1, ended: false });
  await settle();
  const alert = root.querySelector<HTMLElement>(".tab-alert");
  expect(alert?.textContent).toContain(
    "That chat is already open in alpha / Antigravity CLI.",
  );

  click(alert as HTMLElement, "Show it");
  await settle();
  expect(activeTitle(root)).toBe("Antigravity CLI");
});

test("an agy that was too slow to be followed says so until the next start", async () => {
  const { root, spawned } = await app({ resume: "resuming" });
  await open(root, "named");

  emit(spawned, 0, { agy: "slow" });
  await settle();

  expect(root.querySelector(".terminal-notice")).toBeNull();
  expect(root.querySelector(".tab-alert")?.textContent).toContain(
    "Antigravity CLI took too long to answer, so this tab can't follow its chat this time.",
  );
  emit(spawned, 0, { exitCode: 0 });
  await settle();
  click(bar(root), "Start again");
  await settle();
  expect(root.querySelector(".tab-alert")).toBeNull();
});

test("a chat Antigravity no longer has is said to be gone", async () => {
  const { root, spawned } = await app({ resume: "resuming" });
  await open(root, "named");
  const notice = () => root.querySelector(".terminal-notice")?.textContent;
  expect(notice()).toBe("Resuming chat…");

  emit(spawned, 0, { agy: "notFound" });
  await settle();

  expect(notice()).toBe("The saved chat is gone. This is a new one.");
});

test("a resume that dies as it starts twice names Antigravity and offers a new chat", async () => {
  const { root, spawned } = await app({ resume: "resuming", hasChat: true });
  await open(root, "named");
  emit(spawned, 0, { exitCode: 1 });
  await settle();
  click(bar(root), "Start again");
  await settle();
  emit(spawned, 1, { exitCode: 1 });
  await settle();

  expect(bar(root).textContent).toContain(
    "Antigravity CLI couldn't resume this chat.",
  );
  expect(bar(root).textContent).toContain("New chat in this tab");
  // Find chat lists Claude Code's chats only.
  const title = [...bar(root).querySelectorAll("button")].find(
    (b) => b.textContent === "New chat in this tab",
  )?.title;
  expect(title).toBe(
    "A new chat in this folder; type /resume in agy to go back to the old one",
  );
});

test("a chat that came up and exits later is not a failed resume", async () => {
  const { root, spawned } = await app({ resume: "resuming", hasChat: true });
  await open(root, "named");
  for (const nth of [0, 1]) {
    emit(spawned, nth, up(null), { exitCode: 1 });
    await settle();
    expect(bar(root).textContent).toContain("Antigravity CLI exited.");
    click(bar(root), "Start again");
    await settle();
  }
});

test("an agy typed in a shell makes it an Antigravity tab until it ends with no chat", async () => {
  const { root, saves, spawned } = await app();
  await open(root, "PowerShell · work");

  emit(spawned, 0, { chat: "started", cwd: null, wrapped: true, cli: "agy" });
  await settle();
  expect(activeTitle(root)).toBe("Antigravity CLI");
  expect(root.querySelector(".tab-row.active .icon-agy")).not.toBeNull();
  const saved = () => saves.at(-1)?.tabs.find((t) => t.id === 4);
  const shell = { program: "powershell", account: 1, cwd: FOLDER };
  // Nothing to resume yet, so a quit now must find the shell it was.
  expect(saved() ?? shell).toMatchObject(shell);

  emit(spawned, 0, { chat: "ended", saved: false });
  await settle();
  expect(activeTitle(root)).toBe("PowerShell · work");
  expect(saved() ?? shell).toMatchObject(shell);
});

test("a shell after a typed agy's chat keeps its account, now and after a restart", async () => {
  const { root, saves, spawned } = await app();
  await open(root, "PowerShell · work");
  emit(
    spawned,
    0,
    { chat: "started", cwd: null, wrapped: true, cli: "agy" },
    { chat: "kept" },
    up(null),
  );
  await settle();
  // The Antigravity tab itself names no account, and its shell's is kept beside it.
  expect(activeTitle(root)).toBe("Antigravity CLI");
  expect(saves.at(-1)?.tabs.find((t) => t.id === 4)).toMatchObject({
    program: "agy",
    account: 1,
  });

  emit(spawned, 0, { chat: "ended", saved: true }, { exitCode: 0 });
  await settle();
  click(bar(root), "Start again");
  await settle();
  expect(field(spawned.at(-1), "account")).toBe(1);
  await cleanup();

  const tree = saves.at(-1);
  if (!tree) throw new Error("nothing was saved");
  // On its own, as another tab has the same default name.
  const tabs = tree.tabs.filter((t) => t.id === 4);
  const again = await app({ tree: { ...tree, tabs }, ended: [4] });
  await open(again.root, "Antigravity CLI");
  expect(field(again.spawned[0], "account")).toBe(1);
});

for (const typed of [false, true])
  test(`removing the account of ${typed ? "a shell with a typed agy" : "an ended agy tab's shell"} moves that shell and keeps the chat`, async () => {
    let profiles = SAVED;
    const tree = {
      ...TREE,
      tabs: [{ ...tab(2, "named", typed ? "powershell" : "agy"), account: 1 }],
    };
    const { root, saves, spawned } = await app({
      tree,
      ended: typed ? [] : [2],
      profiles: () => profiles,
      removeAccount: (confirmed) => {
        if (!confirmed) return { kind: "inUse", tabs: ["alpha / named"] };
        const on = (id: number) => SAVED.accounts.filter((a) => a.id === id);
        profiles = {
          ...SAVED,
          accounts: on(0),
          retired: on(1),
          revision: 1,
        };
        return { kind: "removed", profiles };
      },
    });
    await open(root, "named");
    expect(field(spawned[0], "account")).toBe(1);
    if (typed) {
      const started = { chat: "started", cwd: null, wrapped: true, cli: "agy" };
      emit(spawned, 0, started, { chat: "kept" }, up(null));
      await settle();
    }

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
    await open(root, "named");

    expect(root.querySelector(".removed-note")).toBeNull();
    if (typed) {
      expect(spawned, "the running chat is left alone").toHaveLength(1);
      emit(spawned, 0, { chat: "ended", saved: true });
      await settle();
    }
    expect(spawned).toHaveLength(2);
    expect(field(spawned.at(-1), "account")).toBe(0);
    expect(saves.at(-1)?.tabs[0]).toMatchObject({ program: "agy", account: 0 });
  });

test("a shell that exits with an unsaved agy in it starts again as the shell, never as agy", async () => {
  const { root, spawned } = await app();
  await open(root, "PowerShell · work");
  emit(
    spawned,
    0,
    { chat: "started", cwd: null, wrapped: true, cli: "agy" },
    { exitCode: 0 },
  );
  await settle();

  expect(bar(root).textContent).not.toContain("Continue last chat");
  click(bar(root), "Start again");
  await settle();
  expect(field(field(spawned.at(-1), "request"), "program")).toBe(
    CHOICES[1]?.program,
  );
});

test("a claude typed after an agy in the same shell keeps the shell's account and not the agy's title", async () => {
  const { root, saves, spawned } = await app();
  await open(root, "PowerShell · work");
  const started = { chat: "started", cwd: null, wrapped: true };
  emit(
    spawned,
    0,
    { ...started, cli: "agy" },
    { chat: "kept" },
    up("Fix the parser"),
    { chat: "ended", saved: true },
  );
  await settle();
  expect(activeTitle(root)).toBe("Fix the parser");

  emit(spawned, 0, { ...started, cli: "claude" });
  await settle();
  expect(activeTitle(root)).toBe("Claude Code · work");
  const saved = () => saves.at(-1)?.tabs.find((t) => t.id === 4);
  expect(saved()).toMatchObject({ program: "agy", account: 1 });

  // It ended with nothing to resume, so the tab is the ended Antigravity chat's again.
  emit(spawned, 0, { chat: "ended", saved: false });
  await settle();
  expect(activeTitle(root)).toBe("Fix the parser");
});

test("Continue last chat waits for each stop's own answer", async () => {
  let answer: ((has: boolean) => void) | undefined;
  let hasChat: boolean | Promise<boolean> = false;
  const { root, spawned } = await app({ lookUp: () => hasChat });
  await open(root, "named");
  emit(spawned, 0, { exitCode: 1 });
  await settle();
  expect(bar(root).textContent).toContain("Continue last chat");

  hasChat = new Promise((resolve) => (answer = resolve));
  click(bar(root), "Start again");
  await settle();
  emit(spawned, 1, { exitCode: 1 });
  await settle();
  expect(bar(root).textContent).not.toContain("Continue last chat");
  answer?.(true);
  await settle();
  expect(bar(root).textContent).not.toContain("Continue last chat");
});

async function environment(root: HTMLElement): Promise<string> {
  click(root, "Edit environment");
  await settle();
  const text = root.querySelector(".env-sheet, [role=dialog]")?.textContent;
  return text ?? "";
}

test("Add folder is offered where the program takes folders, and not on a shell", async () => {
  const { root } = await app({ panel: true });
  await open(root, "named");
  expect(await environment(root)).toContain("Add folder…");
  click(root, "Cancel");
  await settle();

  await open(root, "PowerShell · work");
  const shell = await environment(root);
  expect(shell).toContain("Folders");
  expect(shell).not.toContain("Add folder…");
});
