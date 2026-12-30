import {
  batch,
  createEffect,
  createMemo,
  createResource,
  createSignal,
  on,
  onCleanup,
  onMount,
  untrack,
} from "solid-js";

import {
  type AccountId,
  accountLogins,
  isRemoved,
  preselectedAccount,
  savedColor,
} from "./accounts";
import type { AppSetup } from "./appSetup";
import type { TabName } from "./Approvals";
import { type Board, cleared, markOf, opened, startedTabs } from "./board";
import type { ChatInputs } from "./chatInput";
import { closedFrom, createClosedTabs } from "./closedTabs";
import { createHandChats } from "./handChat";
import {
  createNotifier,
  createWindowFocus,
  createWindowMinimized,
} from "./notify";
import type { Anchor, Side } from "./place";
import type { AgyChat, SpawnSpec } from "./pty";
import { repointed } from "./repoint";
import {
  fromSaved,
  loadTree,
  onWriteStatus,
  resumeChat,
  saveTree,
  toSaved,
} from "./saved";
import type { SidebarState } from "./sidebarState";
import { createSplit } from "./split";
import { createStartArgs } from "./startArgs";
import { installed, shellAccount } from "./tab";
import {
  closeTab,
  emptyTree,
  neighbour,
  type ProjectId,
  removeProject,
  setChatTitle,
  shownTitle,
  tabOrder,
  type TabId,
  type Tree,
  type TreeTab,
  withAccountNames,
} from "./tree";

export interface Opening {
  projectId: ProjectId;
  anchor: Anchor | undefined;
  side: Side;
}

/** A note over one tab, with at most one button besides Dismiss. */
export interface TabAlert {
  text: string;
  action?: { label: string; run: () => void };
}

const AGY_SLOW =
  "Antigravity CLI took too long to answer, so this tab can't follow its chat this time. Start it again to follow it.";

/** The saved tabs, which one is shown, and each tab's run, alert and state on the board. */
export function createTabs(
  setup: AppSetup,
  sidebar: SidebarState,
  inputs: ChatInputs,
) {
  const { profiles, statuses } = setup;
  const [tree, setTree] = createSignal<Tree>(emptyTree());
  const [active, setActive] = createSignal<TabId>();
  const [opening, setOpening] = createSignal<Opening>();
  const [board, setBoard] = createSignal<Board>(new Map());
  // Tabs whose chat ended; the core runs the shell in them until Resume chat.
  const [ended, setEnded] = createSignal<ReadonlySet<TabId>>(new Set());
  const markEnded = (id: TabId, on: boolean) => {
    setEnded((all) => {
      if (all.has(id) === on) return all;
      const next = new Set(all);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  };

  // Nothing is saved until the saved tree is in, or an early save would replace it with an empty one.
  const [restored, setRestored] = createSignal(false);
  const [treeError, setTreeError] = createSignal<string>();
  const [treeNotice, setTreeNotice] = createSignal<string>();
  const savedTree = loadTree();
  createEffect(() => {
    const ready = profiles();
    const choices = setup.programsFailed() ? [] : setup.programList();
    if (!ready || !choices || untrack(restored)) return;
    savedTree.then(
      (loaded) => {
        if (untrack(restored)) return;
        setTree(fromSaved(loaded.tree, ready, choices));
        setEnded(new Set(loaded.ended));
        setTreeNotice(loaded.notice ?? undefined);
        setRestored(true);
      },
      (error: unknown) => {
        setTreeError(String(error));
        setRestored(true);
      },
    );
  });
  // A write error comes from the core as it happens, a retry that later succeeds included.
  const [writeError, setWriteError] = createSignal<string>();
  const [callError, setCallError] = createSignal<string>();
  onMount(() => {
    const listening = onWriteStatus((error) => {
      setWriteError(error ?? undefined);
    });
    onCleanup(() => {
      void listening.then((stop) => {
        stop();
      });
    });
  });
  const closedTabs = createClosedTabs();
  // The tree as it is saved: a shell is as it was before the chat typed in it, which may be from before a rename.
  const kept = (now: Tree): Tree => {
    const current = untrack(profiles);
    const next = hands.toSave(now);
    return current ? withAccountNames(next, current.accounts) : next;
  };
  // One call at a time, so an older tree can never reach the core after a newer one.
  let saving: Promise<void> = Promise.resolve();
  // Rejects when the last save failed, for what may only go on with the core knowing the tree.
  let lastSave: Promise<void> = saving;
  // The closed tabs the core was last told can still come back.
  let coreKeeps: readonly TabId[] = [];
  let savedFirst: () => Promise<void> = () => Promise.resolve();
  const save = (current: Tree) => {
    if (!untrack(restored) || untrack(treeError) !== undefined) return;
    const next = toSaved(current);
    const closed = closedTabs.ids();
    coreKeeps = closed;
    lastSave = saving.then(savedFirst).then(() => saveTree(next, closed));
    saving = lastSave.then(
      () => {
        setCallError(undefined);
      },
      (error: unknown) => {
        setCallError(String(error));
      },
    );
  };
  createEffect(on(() => kept(tree()), save, { defer: true }));

  createEffect(
    on(
      [
        () => profiles() === undefined,
        setup.page,
        () => opening() !== undefined,
      ],
      () => {
        const ids = untrack(profiles)?.accounts.map((a) => a.id) ?? [];
        statuses.refresh(ids);
      },
    ),
  );

  const tabIds = createMemo(() => tree().tabs.map((t) => t.id));
  const tabById = (id: TabId) => tree().tabs.find((t) => t.id === id);
  const shown = () =>
    setup.page() === undefined || setup.overPage() ? active() : undefined;
  const shownTab = () => {
    const id = shown();
    return id === undefined ? undefined : tabById(id);
  };
  const shownProject = () => {
    const id = shownTab()?.projectId;
    return id == null ? undefined : tree().projects.find((p) => p.id === id);
  };
  const split = createSplit(shown);
  const tabName = (id: TabId): TabName => {
    const tab = tabById(id);
    const account = tab?.launch.account;
    const all = profiles();
    const project = tree().projects.find((p) => p.id === tab?.projectId);
    return {
      accountId: account?.id,
      account:
        all?.accounts.find((a) => a.id === account?.id)?.name ??
        account?.name ??
        "Default account",
      color: account && all ? savedColor(all, account.id) : undefined,
      place: tab
        ? `${project?.name ?? "Setup"} / ${shownTitle(tab)}`
        : `tab ${String(id)}`,
    };
  };
  // The tab beside the shown one in a split starts too, so its half is never blank.
  const started = createMemo<ReadonlySet<TabId>>(
    (before) =>
      startedTabs(
        startedTabs(before, shown(), tabIds()),
        split.beside(),
        tabIds(),
      ),
    new Set(),
  );
  const startedIds = createMemo(() =>
    tabIds().filter((id) => started().has(id)),
  );
  createEffect(
    on(shown, (id) => {
      if (id !== undefined) setBoard((b) => opened(b, id));
    }),
  );
  // Each start of a tab's program; 0 holds it stopped, and a new number starts it again.
  const [runs, setRuns] = createSignal<ReadonlyMap<TabId, number>>(new Map());
  const runOf = (id: TabId) => runs().get(id) ?? 1;
  // Arguments asked for one start only, such as Antigravity CLI's `--continue`.
  const startArgs = createStartArgs();
  // Counted up when a tab gets another chat, so a line meant for one is never typed into the next.
  const [chats, setChats] = createSignal<ReadonlyMap<TabId, number>>(new Map());
  const chatOf = (id: TabId) => chats().get(id) ?? 0;
  const otherChat = (id: TabId) => {
    setChats((all) => new Map(all).set(id, (all.get(id) ?? 0) + 1));
  };
  // The run in which a tab's Antigravity CLI was too slow to be followed, so it reports no state until the next.
  const [slowRuns, setSlowRuns] = createSignal<ReadonlyMap<TabId, number>>(
    new Map(),
  );
  // Tabs whose program stopped sending output while it still ran; a new run clears the mark.
  const [lost, setLost] = createSignal<ReadonlySet<TabId>>(new Set());
  // Tabs whose program never started, so their bar says that instead of an exit; a new run clears the mark.
  const [unstarted, setUnstarted] = createSignal<ReadonlySet<TabId>>(new Set());
  // Tabs whose chat failed to resume twice in a row, with what their bar says; a new run clears it.
  const [resumeFailed, setResumeFailed] = createSignal<
    ReadonlyMap<TabId, string>
  >(new Map());
  // Tabs whose chat and variables are still on their way from the closed ones, so nothing may start them yet.
  const [comingBack, setComingBack] = createSignal<ReadonlySet<TabId>>(
    new Set(),
  );
  const setComing = (id: TabId, on: boolean) => {
    setComingBack((all) => {
      const next = new Set(all);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  };
  const setRun = (id: TabId, run: number) => {
    if (untrack(comingBack).has(id)) return;
    // A new run is a new chat, which has drawn nothing yet.
    inputs.lastState.delete(id);
    if (lost().has(id))
      setLost((all) => {
        const next = new Set(all);
        next.delete(id);
        return next;
      });
    if (unstarted().has(id))
      setUnstarted((all) => {
        const next = new Set(all);
        next.delete(id);
        return next;
      });
    if (resumeFailed().has(id))
      setResumeFailed((all) => {
        const next = new Map(all);
        next.delete(id);
        return next;
      });
    startArgs.ran(id, run);
    setRuns((all) => new Map(all).set(id, run));
  };
  const [alerts, setAlerts] = createSignal<ReadonlyMap<TabId, TabAlert>>(
    new Map(),
  );
  const setAlert = (id: TabId, alert: string | TabAlert | undefined) => {
    setAlerts((all) => {
      const next = new Map(all);
      if (alert === undefined) next.delete(id);
      else next.set(id, typeof alert === "string" ? { text: alert } : alert);
      return next;
    });
  };
  // A tab left on a removed account keeps its place but runs nothing until its chat moves.
  const onRemoved = (id: TabId) => {
    const launch = tabById(id)?.launch;
    const shell = launch && ended().has(id) ? shellAccount(launch) : null;
    const account = launch?.account ?? shell;
    const current = profiles();
    return (
      account != null && current !== undefined && isRemoved(current, account.id)
    );
  };
  const isRunning = (id: TabId) =>
    started().has(id) &&
    runOf(id) !== 0 &&
    !onRemoved(id) &&
    !ended().has(id) &&
    markOf(board(), id)?.kind !== "done";
  // The tab's program exited or never started, an ended chat's shell included; its pane offers to start it again.
  const programDown = (id: TabId) =>
    started().has(id) &&
    runOf(id) !== 0 &&
    !onRemoved(id) &&
    markOf(board(), id)?.kind === "done";
  // Same program, folder and account in the same pane, so what it showed stays above.
  const startAgain = (id: TabId, args: readonly string[] = []) => {
    const run = runOf(id) + 1;
    batch(() => {
      hands.handBack(id);
      if (alerts().get(id)?.text === AGY_SLOW) setAlert(id, undefined);
      startArgs.ask(id, run, args);
      setBoard((b) => cleared(b, id));
      setRun(id, run);
    });
  };

  const select = (id: TabId) => {
    if (untrack(setup.inSetup)) {
      // Only setup's own tabs, such as the installer, open while it runs; they show over it.
      if (tabById(id)?.projectId !== null) return;
      setActive(id);
      setup.setOverPage(true);
      sidebar.setDrawer(false);
      return;
    }
    setActive(id);
    setup.showPage(undefined);
    sidebar.setDrawer(false);
  };
  const windowFocused = createWindowFocus();
  const windowPlace = {
    focused: windowFocused,
    minimized: createWindowMinimized(),
  };
  const notify = createNotifier({
    tree,
    board,
    shown,
    alertsOn: setup.alertsSetting.on,
    focused: windowFocused,
    open: (id) => {
      setOpening(undefined);
      select(id);
    },
  });

  // An account that came back on a removed one's folder takes its tabs, with no note: their chats are already there.
  createEffect(() => {
    const current = profiles();
    if (!current) return;
    const now = tree();
    // A renamed account's tabs take its new name, also when a chat handing its tab back brings the old one.
    const next = withAccountNames(repointed(now, current), current.accounts);
    if (next !== now) setTree(next);
  });
  // A tab starting may follow a `/login` in its folder, so its account's sign-in and login are read again then.
  const [loginsChecked, setLoginsChecked] = createSignal(0);
  let runsSeen = new Map<TabId, number>();
  createEffect(() => {
    const now = new Map(startedIds().map((id) => [id, runOf(id)]));
    const started = new Set<AccountId>();
    for (const [id, run] of now) {
      if (run === 0 || runsSeen.get(id) === run) continue;
      const account = untrack(() => tabById(id)?.launch.account?.id);
      if (account != null) started.add(account);
    }
    runsSeen = now;
    if (started.size === 0) return;
    untrack(() => {
      statuses.refresh([...started]);
      setLoginsChecked((n) => n + 1);
    });
  });
  // Who shares a login or an organization, from each folder's own file as it is now, not as when it was added.
  const [logins] = createResource(() => {
    const current = profiles();
    return current && { current, checked: loginsChecked() };
  }, accountLogins);

  const resume = (id: TabId) => {
    resumeChat(id).then(
      () => {
        batch(() => {
          markEnded(id, false);
          setBoard((b) => cleared(b, id));
          setAlert(id, undefined);
          setRun(id, runOf(id) + 1);
          select(id);
        });
      },
      (error: unknown) => {
        setAlert(id, `Could not resume the chat: ${String(error)}`);
      },
    );
  };
  // The tab's chat ended by itself, so it now runs the shell until Resume chat.
  const chatEnded = (id: TabId) => {
    notify(id, { state: "ended" });
    // Its last word may have been a question, which would hold back what is dropped on the shell.
    inputs.lastState.delete(id);
    markEnded(id, true);
    setBoard((b) => cleared(b, id));
  };
  const hands = createHandChats({
    tree,
    setTree,
    choice: (cli) => installed(setup.programList() ?? [], cli),
    runOf,
    setRun,
    isEnded: (id) => ended().has(id),
    markEnded,
    clear: (id) => {
      // The next chat in this shell has drawn no input box yet, whatever the last one said.
      inputs.lastState.delete(id);
      setBoard((b) => cleared(b, id));
    },
    otherChat,
    ended: chatEnded,
    setAlert,
  });

  // A `/login` or `/logout` in a tab changes only its account's folder; a tab with none runs in the default folder, which any account may be.
  const accountsOf = (tabs: readonly TreeTab[]): AccountId[] => {
    const all = untrack(profiles)?.accounts.map((a) => a.id) ?? [];
    if (tabs.some((t) => t.launch.account == null)) return all;
    return [...new Set(tabs.flatMap((t) => t.launch.account?.id ?? []))];
  };
  const heardAgy = (id: TabId, chat: AgyChat) => {
    if (chat.agy === "slow") {
      setSlowRuns((all) => new Map(all).set(id, runOf(id)));
      setAlert(id, AGY_SLOW);
      return;
    }
    if (chat.agy === "openIn") {
      const { tab } = chat;
      setAlert(id, {
        text: `That chat is already open in ${tabName(tab).place}.`,
        action: {
          label: "Show it",
          run: () => {
            setAlert(id, undefined);
            if (tabById(tab)) select(tab);
          },
        },
      });
      return;
    }
    // The saved chat is gone and `agy` opened a new one.
    if (chat.agy === "notFound") otherChat(id);
    const title = chat.agy === "up" ? (chat.title ?? undefined) : undefined;
    setTree(setChatTitle(tree(), id, title));
  };
  // What other parts keep per tab, dropped when it closes.
  const closeHooks: ((id: TabId) => void)[] = [];
  const forgetTab = (id: TabId) => {
    split.forget(id);
    hands.forget(id);
    for (const forget of closeHooks) forget(id);
    inputs.lastState.delete(id);
    setComing(id, false);
  };
  /** Drops the tab without a way back, as for one that never got to open. */
  const discard = (id: TabId) => {
    const closing = tabById(id);
    if (!closing) return;
    const fromSetup = closing.projectId === null;
    const after = fromSetup ? undefined : neighbour(tree(), id);
    setTree(closeTab(tree(), id));
    forgetTab(id);
    if (active() === id) {
      setActive(after);
      if (fromSetup) setup.setOverPage(false);
    }
    statuses.refresh(accountsOf([closing]));
    setup.recheckPrograms();
  };
  /** The user's own close, which the reopen key can undo. */
  const close = (id: TabId) => {
    closedTabs.add(closedFrom(kept(tree()), id));
    discard(id);
  };
  const forgetProject = (id: ProjectId) => {
    closedTabs.forgetProject(id);
    const gone = tree().tabs.filter((t) => t.projectId === id);
    const next = removeProject(tree(), id);
    const current = active();
    setTree(next);
    for (const tab of gone) forgetTab(tab.id);
    if (current !== undefined && !next.tabs.some((t) => t.id === current)) {
      setActive(tabOrder(next)[0]);
    }
    if (opening()?.projectId === id) setOpening(undefined);
    statuses.refresh(accountsOf(gone));
    setup.recheckPrograms();
  };

  return {
    tree,
    setTree,
    active,
    setActive,
    opening,
    setOpening,
    board,
    setBoard,
    ended,
    markEnded,
    restored,
    treeError,
    treeNotice,
    saveError: () => callError() ?? writeError(),
    /** Settles once every tree change queued so far is saved, and rejects when the core didn't take the last; a failed save is tried again first. */
    saved: () => {
      if (untrack(callError) !== undefined) save(untrack(() => kept(tree())));
      return lastSave;
    },
    /** Tells the core at once when a closed tab can't come back any more, as nothing in the tree changed. */
    tellClosed: () => {
      const now = closedTabs.ids();
      if (coreKeeps.some((id) => !now.includes(id)))
        save(untrack(() => kept(tree())));
    },
    /** Holds a new tab stopped until what its closed one had is in it. */
    holdBack: (id: TabId) => {
      setRun(id, 0);
      setComing(id, true);
    },
    letStart: (id: TabId) => {
      setComing(id, false);
      setRun(id, 1);
    },
    comingBack,
    tabIds,
    tabById,
    titleOf: (id: TabId) => {
      const tab = tabById(id);
      return tab && shownTitle(tab);
    },
    // Every sign-in tab, shown or not, so each one watches its account from the start.
    signInTabs: createMemo(() => tree().tabs.filter((t) => t.launch.signIn)),
    stoppedTab: () => {
      const tab = shownTab();
      return tab && programDown(tab.id) ? tab : undefined;
    },
    shown,
    shownTab,
    shownProject,
    split,
    tabName,
    startedIds,
    runOf,
    setRun,
    chatOf,
    otherChat,
    /** The tab's Antigravity CLI runs unfollowed, so nothing says when it is idle. */
    unfollowed: (id: TabId) => slowRuns().get(id) === runOf(id),
    specOf: (tab: TreeTab): SpawnSpec =>
      startArgs.specFor(tab.id, tab.launch.spec, runOf(tab.id)),
    // An ended chat's tab runs the shell, so that is what starts again; its menu still offers Resume chat.
    restartLabelOf: (tab: TreeTab) =>
      ended().has(tab.id) ? "Shell" : tab.launch.label,
    alerts,
    setAlert,
    onRemoved,
    // The tab's own chat ended, so its menu offers Resume; a removed account's tab moves instead.
    endedHere: (id: TabId) => ended().has(id) && !onRemoved(id),
    isRunning,
    programDown,
    programLost: (id: TabId) => lost().has(id),
    resumeFailure: (id: TabId) => resumeFailed().get(id),
    markResumeFailed: (id: TabId, text: string) => {
      setResumeFailed((all) => new Map(all).set(id, text));
    },
    markLost: (id: TabId) => {
      setLost((all) => new Set(all).add(id));
    },
    neverStarted: (id: TabId) => unstarted().has(id),
    markUnstarted: (id: TabId) => {
      setUnstarted((all) => new Set(all).add(id));
    },
    startAgain,
    /** Arguments for the first start of a tab about to be added. */
    askFirstStart: (id: TabId, args: readonly string[]) => {
      startArgs.ask(id, 1, args);
    },
    select,
    windowFocused,
    windowPlace,
    notify,
    logins,
    defaultTarget: () => {
      const current = profiles();
      if (!current) return undefined;
      const id = preselectedAccount(current);
      return current.accounts.find((a) => a.id === id);
    },
    resume,
    chatEnded,
    heardAgy,
    hands,
    // Only a `claude` that bypassed the wrapper lacks the tab's links; a removed account's tab runs nothing at all.
    handBarShown: () => {
      const id = shown();
      return id !== undefined &&
        hands.byHand(id) &&
        hands.unwrapped(id) &&
        !onRemoved(id)
        ? id
        : undefined;
    },
    /** What the core must have before it hears that a tab is gone, since it takes nothing for one after that. */
    saveFirst: (saved: () => Promise<void>) => {
      savedFirst = saved;
    },
    whenClosed: (forget: (id: TabId) => void) => {
      closeHooks.push(forget);
    },
    close,
    discard,
    closedTabs,
    forgetProject,
  };
}

export type Tabs = ReturnType<typeof createTabs>;
