import { batch, createSignal } from "solid-js";

import type { HandChat, ProgramChoice } from "./pty";
import { reopenAsClaude } from "./saved";
import { isOtherCli, shellAccount, type Tab } from "./tab";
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
  /** It can be resumed, so it is the tab's own chat now. */
  kept: boolean;
  /** The tab moved to another account meanwhile, so the shell below the chat is replaced once the chat ends. */
  moved: boolean;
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
): Tree {
  return withLaunch(tree, id, (t) => {
    const account = shellAccount(t.launch);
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
      ...(isOtherCli(cli)
        ? { account: null, shellAccount: account }
        : { account, shellAccount: null }),
      imagePasteKey: choice?.imagePasteKey ?? null,
      input: null,
    };
  });
}

/** The tab as it was before the chat, which ended without anything to resume. */
export function backToShell(tree: Tree, id: TabId, before: Tab): Tree {
  // Extra folders can be edited while the chat runs, and that edit stays.
  return withLaunch(tree, id, ({ launch }) => ({
    ...before,
    spec: { ...before.spec, dirs: launch.spec.dirs },
  }));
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
  /** The tab left the chat it had, so the next one there is another. */
  otherChat: (id: TabId) => void;
  /** The tab's chat ended by itself, as when a Claude tab's `claude` exits. */
  ended: (id: TabId) => void;
  setAlert: (id: TabId, alert: string | undefined) => void;
}

/** Shell tabs running a `claude` or `agy` the user started, which the tab follows as its chat until it ends. */
export function createHandChats(app: HandApp) {
  const [starts, setStarts] = createSignal<ReadonlyMap<TabId, HandStart>>(
    new Map(),
  );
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

  /** A chat with nothing to resume is over, or about to be stopped: the tab is what it was before it. */
  const handBack = (id: TabId) => {
    const start = starts().get(id);
    if (!start || start.kept) return;
    batch(() => {
      forget(id);
      const back = backToShell(app.tree(), id, start.launch);
      app.setTree(setChatTitle(back, id, start.chatTitle));
      app.markEnded(id, start.ended);
      app.otherChat(id);
    });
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
          kept: false,
          moved: false,
        };
        setStarts((all) => new Map(all).set(id, start));
        const { cli } = chat;
        app.setTree(
          startedByHand(app.tree(), id, cli, app.choice(cli), chat.cwd),
        );
        app.markEnded(id, false);
        app.otherChat(id);
        app.clear(id);
      });
      return;
    }
    const start = startOf(id);
    if (chat.chat === "kept") {
      if (start && !start.kept)
        setStarts((all) => new Map(all).set(id, { ...start, kept: true }));
      return;
    }
    batch(() => {
      if (chat.saved) {
        forget(id);
        app.ended(id);
        if (start?.moved) app.setRun(id, start.run + 1);
        return;
      }
      handBack(id);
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
    unwrapped: (id: TabId) => {
      const start = startOf(id);
      // Reopening would drop the tab's ended chat for one that has nothing to resume yet.
      return start?.wrapped === false && (start.kept || !start.ended);
    },
    /** The tree to save: a tab whose chat can't be resumed yet goes in as it was before it. */
    toSave: (tree: Tree): Tree => {
      let next = tree;
      for (const [id, start] of starts())
        if (!start.kept) next = backToShell(next, id, start.launch);
      return next;
    },
    handBack,
    /** The running chat goes on; its shell, still on the account the tab left, does not outlive it. */
    shellMoved: (id: TabId) => {
      const start = startOf(id);
      if (start)
        setStarts((all) => new Map(all).set(id, { ...start, moved: true }));
    },
    heard,
    reopen,
    forget,
  };
}
