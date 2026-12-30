import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import {
  activeTitle,
  button,
  CHOICES,
  cleanup,
  click,
  emit,
  field,
  open,
  openSettings,
  ptyCore,
  renderApp,
  SAVED,
  settle,
  sidebarTitles,
} from "./harness";
import { EMPTY_VIEW } from "./live";
import type { ProgramChoice } from "./pty";
import type { SavedTab, SavedTree } from "./saved";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\alpha`;
const NAME = "Fake parser fix";
const [CLAUDE] = CHOICES;
if (!CLAUDE) throw new Error("no Claude choice");
const AGY: ProgramChoice = { ...CLAUDE, id: "agy", label: "Antigravity CLI" };

function saved(
  id: number,
  title: string,
  account = 1,
  program = "claude",
): SavedTab {
  return {
    id,
    projectId: 1,
    parentId: null,
    title,
    program,
    cwd: FOLDER,
    account,
  };
}

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    saved(2, "Claude Code · work"),
    saved(3, "my own name"),
    saved(4, "Claude Code · personal", 0),
    saved(5, "PowerShell · work", 1, "powershell"),
    saved(6, "Antigravity CLI", 1, "agy"),
    // Out of step from a rename made before titles followed, so it may be the user's own.
    saved(7, "Claude Code · older"),
  ],
  nextId: 8,
};

async function app(
  options: {
    tree?: SavedTree;
    ended?: number[];
    fails?: boolean;
    profiles?: Profiles;
  } = {},
) {
  let profiles = options.profiles ?? SAVED;
  const pty = ptyCore();
  const saves: SavedTree[] = [];
  const root = await renderApp(() => profiles, {
    ...pty.core,
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({
      tree: options.tree ?? TREE,
      notice: null,
      ended: options.ended ?? [],
    }),
    tree_save: (args) => {
      saves.push(field(args, "tree") as SavedTree);
    },
    rename_account: (args) => {
      if (options.fails) throw new Error("that name is taken");
      profiles = {
        ...profiles,
        accounts: profiles.accounts.map((a) =>
          a.id === field(args, "id")
            ? { ...a, name: String(field(args, "name")) }
            : a,
        ),
        revision: profiles.revision + 1,
      };
      return profiles;
    },
  });
  return { root, saves, spawned: pty.spawned, profiles: () => profiles };
}

/** Renames the account "work" to "client" in Settings. */
async function rename(root: HTMLElement): Promise<void> {
  openSettings(root);
  await settle();
  const work = [...root.querySelectorAll<HTMLElement>(".accounts li")].find(
    (li) => li.querySelector("strong")?.textContent === "work",
  );
  button(work ?? root, "Rename").click();
  const input = root.querySelector<HTMLInputElement>(
    '.accounts input[name="name"]',
  );
  if (!input) throw new Error("no rename field");
  input.value = "client";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.closest("form")?.requestSubmit();
  await settle();
  await settle();
}

async function named(tab: number): Promise<void> {
  await emitEvent("live", {
    ...EMPTY_VIEW,
    tabs: [
      {
        tab,
        account: 1,
        chatName: NAME,
        context: null,
        contextTokens: null,
        cacheExpiresAt: null,
        model: null,
        keptTheirs: false,
        untold: false,
        outputs: [],
        tasks: [],
        done: [],
        finished: 0,
      },
    ],
  });
  await settle();
}

const titleOf = (tree: SavedTree | undefined, id: number) =>
  tree?.tabs.find((t) => t.id === id)?.title;

test("an account's new name reaches its tabs' default titles and no other title", async () => {
  // None of them runs, and the first is an ended chat's shell.
  const { root, saves, spawned } = await app({ ended: [2] });

  await rename(root);

  const titles = [
    "Claude Code · client",
    "my own name",
    "Claude Code · personal",
    "PowerShell · client",
    "Antigravity CLI",
    "Claude Code · older",
  ];
  expect(sidebarTitles(root)).toEqual(titles);
  expect(saves.at(-1)?.tabs.map((t) => t.title)).toEqual(titles);
  expect(saves.at(-1)?.tabs.map((t) => t.account)).toEqual([1, 1, 0, 1, 1, 1]);
  expect(spawned).toEqual([]);
});

test("a chat's name still shows after its account is renamed, and after a restart", async () => {
  const first = await app();
  await open(first.root, "Claude Code · work");
  await named(2);

  await rename(first.root);

  expect(sidebarTitles(first.root)[0]).toBe(NAME);
  expect(first.spawned, "its program runs on").toHaveLength(1);
  const tree = first.saves.at(-1);
  if (!tree) throw new Error("nothing was saved");
  expect(JSON.stringify(first.saves)).not.toContain(NAME);
  const profiles = first.profiles();
  await cleanup();

  const again = await app({ tree, profiles });
  expect(sidebarTitles(again.root)[0]).toBe("Claude Code · client");
  await open(again.root, "Claude Code · client");
  await named(2);
  expect(activeTitle(again.root)).toBe(NAME);
});

test("a shell keeps the new name when a chat typed in it before the rename ends", async () => {
  const { root, saves, spawned } = await app();
  await open(root, "PowerShell · work");
  emit(spawned, 0, {
    chat: "started",
    cwd: null,
    wrapped: true,
    cli: "claude",
  });
  await settle();

  await rename(root);
  expect(titleOf(saves.at(-1), 5), "saved as the shell it was").toBe(
    "PowerShell · client",
  );

  emit(spawned, 0, { chat: "ended", saved: false });
  await settle();
  expect(sidebarTitles(root)[3]).toBe("PowerShell · client");
  expect(titleOf(saves.at(-1), 5)).toBe("PowerShell · client");
});

test("a rename that fails changes no tab", async () => {
  const { root, saves } = await app({ fails: true });
  const before = sidebarTitles(root);

  await rename(root);

  expect(root.textContent).toContain("that name is taken");
  expect(sidebarTitles(root)).toEqual(before);
  expect(saves).toEqual([]);
  click(root, "Cancel");
});
