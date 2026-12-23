import { batch, createSignal } from "solid-js";

import type { HandChat, ProgramChoice } from "./pty";
import { reopenAsClaude } from "./saved";
import { isOtherCli, type Tab, type TabAccount } from "./tab";
import {
  defaultTitle,
  setChatTitle,
  type TabId,
  type Tree,
  type TreeTab,
} from "./tree";

/** What a shell tab was before a chat started in it, so a chat that never saved can hand the tab back. */
export interface HandStart {
  /** The tab's run when it started, so a restart of the tab forgets it. */
  run: number;
  launch: Tab;
  ended: boolean;
  chatTitle: string | undefined;
  /** It came through Cerberus's `claude`, so it has the tab's messages and live cards. */
  wrapped: boolean;
}

const NAMES = { claude: "Claude Code", agy: "Antigravity CLI" } as const;

function withLaunch(
  tree: Tree,
  id: TabId,
  launch: (tab: TreeTab) => Tab,
): Tree {
  return {
    ...tree,
    tabs: tree.tabs.map((t) => {
      if (t.id !== id) return t;
      const next = launch(t);
      const title =
        t.title === defaultTitle(t.launch) ? defaultTitle(next) : t.title;
      // The title belonged to the chat the tab leaves.
      return { ...t, title, launch: next, chatTitle: undefined };
    }),
  };
}

/** The tab as one of the chat's CLI, on its own account if that has one, in the chat's folder, so a restart resumes that chat. */
export function startedByHand(
  tree: Tree,
  id: TabId,
  cli: "claude" | "agy",
  choice: ProgramChoice | undefined,
  cwd: string | null,
  /** The account the shell runs on, which a tab that was an Antigravity one no longer names. */
  shellAccount?: TabAccount | null,
): Tree {
  return withLaunch(tree, id, (t) => {
    const account = isOtherCli(cli) ? null : (shellAccount ?? t.launch.account);
    return {
      ...t.launch,
      program: cli,
      label: choice?.label ?? NAMES[cli],
      spec: {
        ...t.launch.spec,
        program: choice?.program ?? cli,
        args: choice?.args ?? [],
        cwd: cwd ?? t.launch.spec.cwd,
        account: account?.id ?? null,
      },
      account,
      imagePasteKey: choice?.imagePasteKey ?? null,
      input: null,
    };
  });
}

/** The tab as it was before the chat, which ended without anything to resume. */
export function backToShell(tree: Tree, id: TabId, before: Tab): Tree {
  return withLaunch(tree, id, () => before);
}

/** What the hand-started chats need from the app. */
export interface HandApp {
  tree: () => Tree;
  setTree: (tree: Tree) => void;
  choice: (cli: "claude" | "agy") => ProgramChoice | undefined;
  runOf: (id: TabId) => number;
  setRun: (id: TabId, run: number) => void;
  isEnded: (id: TabId) => boolean;
  markEnded: (id: TabId, on: boolean) => void;
  /** Forgets the tab's board mark. */
  clear: (id: TabId) => void;
  /** The tab's chat ended by itself, as when a Claude tab's `claude` exits. */
  ended: (id: TabId) => void;
  setAlert: (id: TabId, alert: string | undefined) => void;
}

/** Shell tabs running a `claude` or `agy` the user started, which the tab follows as its chat until it ends. */
export function createHandChats(app: HandApp) {
  const [starts, setStarts] = createSignal<ReadonlyMap<TabId, HandStart>>(
    new Map(),
  );
  // Each shell's own account for as long as it runs, kept over the chats started in it.
  const shells = new Map<TabId, { run: number; account: TabAccount | null }>();
  const forget = (id: TabId) => {
    setStarts((all) => {
      if (!all.has(id)) return all;
      const next = new Map(all);
      next.delete(id);
      return next;
    });
  };
  const startOf = (id: TabId) => {
    const start = starts().get(id);
    return start?.run === app.runOf(id) ? start : undefined;
  };

  const heard = (id: TabId, chat: HandChat) => {
    const tab = app.tree().tabs.find((t) => t.id === id);
    if (!tab) return;
    if (chat.chat === "started") {
      batch(() => {
        const start = {
          run: app.runOf(id),
          launch: tab.launch,
          ended: app.isEnded(id),
          chatTitle: tab.chatTitle,
          wrapped: chat.wrapped,
        };
        setStarts((all) => new Map(all).set(id, start));
        const { cli } = chat;
        let shell = shells.get(id);
        if (shell?.run !== start.run) {
          shell = { run: start.run, account: tab.launch.account };
          shells.set(id, shell);
        }
        app.setTree(
          startedByHand(
            app.tree(),
            id,
            cli,
            app.choice(cli),
            chat.cwd,
            shell.account,
          ),
        );
        app.markEnded(id, false);
        app.clear(id);
      });
      return;
    }
    const start = startOf(id);
    batch(() => {
      forget(id);
      if (chat.saved) {
        app.ended(id);
        return;
      }
      // Nothing to resume, so the tab is what it was before the chat.
      if (start) {
        const back = backToShell(app.tree(), id, start.launch);
        app.setTree(setChatTitle(back, id, start.chatTitle));
        app.markEnded(id, start.ended);
      }
      app.clear(id);
    });
  };

  /** Stops the shell and its `claude`, then starts the tab as a Claude tab resuming that chat. */
  const reopen = (id: TabId) => {
    const run = app.runOf(id);
    batch(() => {
      forget(id);
      app.setRun(id, 0);
      app.clear(id);
      app.setAlert(id, undefined);
    });
    reopenAsClaude(id).then(
      () => {
        batch(() => {
          app.markEnded(id, false);
          app.setRun(id, run + 1);
        });
      },
      (error: unknown) => {
        batch(() => {
          app.setAlert(
            id,
            `Could not reopen as a Claude tab: ${String(error)}`,
          );
          app.setRun(id, run + 1);
        });
      },
    );
  };

  return {
    byHand: (id: TabId) => startOf(id) !== undefined,
    /** Started outside the wrapper, so it lacks the tab's messages and live cards. */
    unwrapped: (id: TabId) => startOf(id)?.wrapped === false,
    heard,
    reopen,
    forget,
  };
}
