import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { AccountId, Profiles } from "./accounts";
import type { ProgramChoice } from "./pty";
import { installed, isOtherCli, shellAccount, type Tab } from "./tab";
import type {
  Project,
  ProjectId,
  TabHandoff,
  TabId,
  Tree,
  TreeTab,
} from "./tree";

export interface SavedTab {
  id: TabId;
  projectId: ProjectId;
  parentId: TabId | null;
  title: string;
  program: string;
  cwd: string | null;
  account: AccountId | null;
  /** Folders beside `cwd`, passed to the chat's program as `--add-dir` on each start; the core always sends it. */
  dirs?: string[];
  /** Only a coder tab's; the core reads a missing one as none. */
  handoff?: TabHandoff | null;
}

export interface SavedTree {
  projects: Project[];
  tabs: SavedTab[];
  nextId: number;
}

export interface Loaded {
  tree: SavedTree;
  /** Set when an unreadable file was set aside and Cerberus started with no saved tabs. */
  notice: string | null;
  /** Tabs whose chat ended; they start as the shell until Resume chat. */
  ended: TabId[];
}

export function loadTree(): Promise<Loaded> {
  return invoke<Loaded>("tree_load");
}

/** `closed`: the closed tabs that can still come back, whose chats and variables the core keeps in memory. */
export function saveTree(
  tree: SavedTree,
  closed: readonly TabId[],
): Promise<void> {
  return invoke("tree_save", { tree, closed });
}

/** Lets the tab start `claude --resume` again; the caller restarts the tab. */
export function resumeChat(tab: TabId): Promise<void> {
  return invoke("resume_chat", { tab });
}

/** Waits until the stopped tab's shell and the `claude` started in it have ended; the caller then starts it as a Claude tab. */
export function reopenAsClaude(tab: TabId): Promise<void> {
  return invoke("reopen_as_claude", { tab });
}

/** Hears each change in whether the disk holds the latest tree: the error, or `null` once it does. */
export function onWriteStatus(
  handler: (error: string | null) => void,
): Promise<UnlistenFn> {
  return listen<string | null>("tree-save", (event) => {
    handler(event.payload);
  });
}

/** Setup tabs, such as signing an account in, are left out because they belong to that moment only. */
export function toSaved(tree: Tree): SavedTree {
  const tabs = tree.tabs.flatMap((tab): SavedTab[] =>
    tab.projectId === null
      ? []
      : [
          {
            id: tab.id,
            projectId: tab.projectId,
            parentId: tab.parentId,
            title: tab.title,
            program: tab.launch.program,
            cwd: tab.launch.spec.cwd,
            account: shellAccount(tab.launch)?.id ?? null,
            dirs: tab.launch.spec.dirs ?? [],
            ...(tab.handoff ? { handoff: tab.handoff } : {}),
          },
        ],
  );
  return { projects: tree.projects, tabs, nextId: tree.nextId };
}

// Looked up again so an updated install is used, and a missing program fails visibly in its tab.
function launchOf(
  saved: SavedTab,
  profiles: Profiles,
  programs: readonly ProgramChoice[],
): Tab {
  const choice = installed(programs, saved.program);
  // Codex CLI never runs on an account, whatever an older save says; an Antigravity tab's is its shell's.
  const accountId = saved.program === "codex" ? null : saved.account;
  const account =
    accountId === null
      ? null
      : {
          id: accountId,
          name:
            [...profiles.accounts, ...profiles.retired].find(
              (a) => a.id === accountId,
            )?.name ?? "removed account",
        };
  return {
    program: saved.program,
    label: choice?.label ?? saved.program,
    spec: {
      program: choice?.program ?? saved.program,
      args: choice?.args ?? [],
      cwd: saved.cwd,
      account: accountId,
      dirs: saved.dirs ?? [],
    },
    imagePasteKey: choice?.imagePasteKey ?? null,
    ...(isOtherCli(saved.program)
      ? { account: null, shellAccount: account }
      : { account }),
    input: null,
    signIn: false,
  };
}

export function fromSaved(
  saved: SavedTree,
  profiles: Profiles,
  programs: readonly ProgramChoice[],
): Tree {
  const tabs = saved.tabs.map((tab): TreeTab => ({
    id: tab.id,
    projectId: tab.projectId,
    parentId: tab.parentId,
    title: tab.title,
    launch: launchOf(tab, profiles, programs),
    ...(tab.handoff ? { handoff: tab.handoff } : {}),
  }));
  return { projects: saved.projects, tabs, nextId: saved.nextId };
}
