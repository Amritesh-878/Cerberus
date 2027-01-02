import { listen } from "@tauri-apps/api/event";
import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onMount,
} from "solid-js";

import type { Account } from "./accounts";
import { createAddDirQueue } from "./addDirQueue";
import { createAgyAddDirs } from "./agyAddDir";
import { answerAgyLooks } from "./agyPrompt";
import { answerAgyLoads } from "./agyTools";
import { createAppSetup } from "./appSetup";
import { type LiveState, nextWaiting, reported } from "./board";
import { createCacheHints } from "./cacheHint";
import { cardMenuOpen } from "./Cards";
import { chatNamed } from "./chatNames";
import { createChatInputs } from "./chatInput";
import { createChecklists } from "./checklist";
import { takeChat } from "./carry";
import { createClosing } from "./closing";
import type { Elsewhere } from "./chatSearch";
import { answerCoreTypes } from "./coreTypes";
import {
  applyEnvironment,
  dirsFull,
  type EnvironmentChange,
} from "./environment";
import { isRedoKey, shortcutFor } from "./keys";
import type { PickedLink } from "./links";
import { createLimitMoves } from "./limitMoves";
import { createLoginWatch } from "./loginWatch";
import { createMessaging } from "./messaging";
import { followOpenRequests } from "./open";
import { createReopen } from "./reopenTab";
import { createShortcutKeys } from "./shortcutKeys";
import { createSidebarState } from "./sidebarState";
import { createStageState } from "./stageState";
import { Prefills } from "./startTask";
import { runsChat } from "./tab";
import { createTabLaunch } from "./tabLaunch";
import type { MenuPlace } from "./TabMenu";
import { createTabs } from "./tabsState";
import { createTaskFlow } from "./taskFlow";
import { createNumbersHeld, numberedTabs, tabNumber } from "./tabNumbers";
import { stepTab, tabOrder, type TabId } from "./tree";
import { followTyping } from "./typingFocus";
import { createUpdates } from "./updateState";

function inTerminal(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(".xterm") !== null;
}

/** A field of Cerberus's own; the terminal's hidden one is the program's. */
function inTextField(target: EventTarget | null): boolean {
  return (
    target instanceof Element &&
    !inTerminal(target) &&
    target.closest("input, textarea, [contenteditable]") !== null
  );
}

/** Every part of the window's state, made in the order they depend on each other. */
export function createAppModel() {
  const setup = createAppSetup();
  const updates = createUpdates({
    shown: () => setup.page() === "accounts" && !setup.overPage(),
    show: () => {
      setup.showPage("accounts");
    },
    clear: () =>
      !setup.inSetup() && !otherDialog() && limits.limitShown() === undefined,
    changed: setup.changed,
  });
  const keys = createShortcutKeys(setup);
  const sidebar = createSidebarState(setup);
  const inputs = createChatInputs();
  const tabs = createTabs(setup, sidebar, inputs);
  const { shown, tabById, setAlert } = tabs;
  const checklists = createChecklists();
  tabs.whenClosed(checklists.forget);
  tabs.saveFirst(checklists.notesSaved);
  const closing = createClosing(tabs, checklists.saveNotes);
  const messaging = createMessaging();
  const stage = createStageState(setup, sidebar, tabs);
  const launch = createTabLaunch(setup, sidebar, tabs);
  const reopening = createReopen(setup, tabs, checklists.cameBack);
  // A started task's prompt, typed once its chat is ready.
  const prefills = new Prefills();
  const limits = createLimitMoves(setup, tabs, prefills);
  const logins = createLoginWatch({
    tabs: () => tabs.tree().tabs,
    accounts: () => setup.profiles()?.accounts,
  });
  const live = limits.live;
  createEffect(() => {
    const now = tabs.tree();
    const next = chatNamed(
      now,
      live().tabs,
      setup.profiles()?.live === true,
      tabs.ended(),
    );
    if (next !== now) tabs.setTree(next);
  });
  // Once per run, after setup: a first run has enough questions of its own.
  let started = false;
  createEffect(() => {
    if (started || !tabs.restored() || setup.inSetup()) return;
    started = true;
    updates.start();
  });
  const tasks = createTaskFlow({
    setup,
    tabs,
    inputs,
    prefills,
    live,
    moving: limits.moving,
    messages: messaging.snapshot,
  });
  const addDirs = createAddDirQueue({ inputs, setAlert, runOf: tabs.runOf });
  const programOf = (id: TabId) => tabById(id)?.launch.program;
  const agyAddDirs = createAgyAddDirs({
    inputs,
    setAlert,
    alertOf: (id) => tabs.alerts().get(id),
    runOf: tabs.runOf,
    isRunning: (id) => programOf(id) === "agy" && tabs.isRunning(id),
    hasFolder: (id, folder) =>
      tabById(id)?.launch.spec.dirs?.includes(folder) ?? false,
  });
  onCleanup(agyAddDirs.stop);
  answerAgyLooks(inputs);
  answerAgyLoads(inputs);
  answerCoreTypes(inputs, (id) => {
    addDirs.send(id);
  });
  // Each idle chat's clock, for the hint that its prompt cache has expired.
  const cacheHints = createCacheHints();

  // Holds its tab, so switching tabs cannot move another chat, and `chosen` opens it at the confirm step as Continue on does.
  const [pillMenu, setPillMenu] = createSignal<{
    at: MenuPlace;
    tab: TabId;
    chosen?: Account;
  }>();
  // The link right-clicked in a terminal, and what gives that terminal the keyboard back.
  const [linkMenu, setLinkMenu] = createSignal<
    PickedLink & { focus: () => void }
  >();
  const [sheet, setSheet] = createSignal(false);
  // The sidebar's own row menu, a layer like the tab menu above.
  const [sidebarMenu, setSidebarMenu] = createSignal(false);
  const [finding, setFinding] = createSignal(false);

  // Only a saved tab has a checklist and notes, since a setup tab's would be lost, and only one whose chat Cerberus follows.
  const hasChecklist = (id: TabId | undefined) => {
    const tab = id === undefined ? undefined : tabById(id);
    const program = tab?.launch.program;
    return (
      (program === "claude" || program === "agy") && tab?.projectId != null
    );
  };

  // The tab whose Edit environment dialog is open, and the tabs whose change is still being applied.
  const [editing, setEditing] = createSignal<TabId>();
  const [applying, setApplying] = createSignal<ReadonlySet<TabId>>(new Set());
  const environment = {
    tree: tabs.tree,
    setTree: tabs.setTree,
    runOf: tabs.runOf,
    setRun: tabs.setRun,
    addDir: (id: TabId, folder: string) => {
      if (!tabs.isRunning(id)) return;
      if (programOf(id) === "claude") addDirs.add(id, folder);
      if (programOf(id) === "agy") agyAddDirs.add(id, folder);
    },
    handBack: tabs.hands.handBack,
    setAlert,
  };
  const environmentBusy = (id: TabId) =>
    applying().has(id) || tabs.comingBack().has(id);
  const saveEnvironment = (id: TabId, change: EnvironmentChange) => {
    setApplying((all) => new Set(all).add(id));
    return applyEnvironment(environment, id, change).finally(() => {
      setApplying((all) => {
        const next = new Set(all);
        next.delete(id);
        return next;
      });
    });
  };

  // One the user opened, or that asks something; the notice of a failed reopen waits for these.
  const dialogOpen = () =>
    editing() !== undefined ||
    tasks.startingTask() !== undefined ||
    limits.moveFailed() !== undefined ||
    tasks.handoffFailed() !== undefined ||
    finding() ||
    closing.question() !== undefined ||
    stage.serviceForm() !== undefined ||
    sheet();
  // A modal dialog other than the limit popup is open.
  const otherDialog = () => dialogOpen() || reopening.failed() !== undefined;
  const menuOpen = () =>
    pillMenu() !== undefined ||
    linkMenu() !== undefined ||
    cardMenuOpen() ||
    sidebarMenu() ||
    tabs.opening() !== undefined;
  // Only after the key that closed the last one is over, or that Escape would close the notice too.
  const [nothingOpen, setNothingOpen] = createSignal(true);
  createEffect(() => {
    if (dialogOpen() || menuOpen()) {
      setNothingOpen(false);
      return;
    }
    const timer = setTimeout(() => setNothingOpen(true));
    onCleanup(() => {
      clearTimeout(timer);
    });
  });
  // Any layer over the window, menus included; window shortcuts wait for it so two never stack.
  const layerOpen = () =>
    otherDialog() ||
    menuOpen() ||
    limits.limitShown() !== undefined ||
    limits.warnShown() !== undefined;
  const chatShown = () => {
    const tab = tabs.shownTab();
    const program = tab?.launch.program;
    return tab !== undefined &&
      runsChat(program ?? "") &&
      tabs.isRunning(tab.id)
      ? tab.id
      : undefined;
  };

  /** Says so when the chat waits for an answer, since typed text would land on the open question and could answer it. */
  const heldByQuestion = (id: TabId): boolean => {
    if (inputs.lastState.get(id) !== "asking") return false;
    setAlert(id, "Answer the chat's question first.");
    return true;
  };

  // Settings would close or cover a dialog or its question, a tab's own sign-in popup included, so these do nothing under one; `showPage` itself never leaves setup.
  const onAccounts = (show: () => void) => () => {
    if (setup.profiles() === undefined) return;
    if (layerOpen() || document.querySelector('[aria-modal="true"]')) return;
    sidebar.setDrawer(false);
    show();
  };
  /** For the gear's menu, the macOS menu and the keys alike. */
  const settingsActions = {
    settings: onAccounts(() => {
      setup.showPage("accounts");
    }),
    checkUpdates: onAccounts(updates.checkFromMenu),
    shortcuts: () => setSheet((open) => !open),
  };

  followOpenRequests({
    tree: tabs.tree,
    shown,
    // A request waits in the core until setup ends, so it cannot open a tab past it.
    restored: () => tabs.restored() && !setup.inSetup(),
    // A picker left open would cover the tab the command asked for.
    select: (id) => {
      tabs.setOpening(undefined);
      tabs.select(id);
    },
    newTabIn: launch.newTabIn,
  });

  const numbered = createMemo(() =>
    numberedTabs(tabs.tree(), sidebar.folded()),
  );
  const numbersHeld = createNumbersHeld();
  const numberOf = (id: TabId) => {
    const shown = numbersHeld() && !layerOpen() && !setup.inSetup();
    const at = shown ? numbered().indexOf(id) : -1;
    return at === -1 ? undefined : at + 1;
  };
  /** Goes to the tab a press names by its number; a number no tab has stays with the program. */
  const onNumber = (event: KeyboardEvent) => {
    const id = numbered()[(tabNumber(event) ?? 0) - 1];
    if (id === undefined || setup.inSetup()) return;
    const blocked = layerOpen();
    if (blocked && !inTerminal(event.target)) return;
    event.preventDefault();
    event.stopPropagation();
    if (!blocked) tabs.select(id);
  };

  const onShortcut = (event: KeyboardEvent) => {
    if (keys.waiting()) return;
    if (isRedoKey(event) && inTextField(event.target)) return;
    const shortcut = shortcutFor(event, undefined, keys.bindings());
    if (setup.profiles() === undefined) return;
    if (!shortcut) {
      onNumber(event);
      return;
    }
    // Under a layer the keys stay with it, as a shortcut could stack a second one or close the tab it is about; its own toggle still works.
    const ownToggle =
      (shortcut === "shortcuts" && sheet()) ||
      (shortcut === "findChat" && finding());
    const blocked = layerOpen() && !ownToggle;
    // A key Cerberus takes never reaches a program, though a layer over its terminal stops what it does.
    if (blocked && !inTerminal(event.target)) return;
    event.preventDefault();
    event.stopPropagation();
    if (blocked) return;
    const inSetup = setup.inSetup();
    if (shortcut === "shortcuts") {
      settingsActions.shortcuts();
    } else if (shortcut === "settings") {
      settingsActions.settings();
    } else if (shortcut === "panel") {
      if (!inSetup) setup.panel.toggle();
    } else if (shortcut === "projectCards" || shortcut === "sessionCards") {
      const tab = shortcut === "projectCards" ? "project" : "session";
      if (!inSetup) setup.panel.showTab(tab);
    } else if (shortcut === "findChat") {
      if (!inSetup) setFinding((open) => !open);
    } else if (shortcut === "sidebar") {
      if (!inSetup) sidebar.toggleSidebar();
    } else if (inSetup && shortcut !== "closeTab") {
      return;
    } else if (shortcut === "nextTab" || shortcut === "previousTab") {
      const id = stepTab(tabs.tree(), shown(), shortcut === "nextTab" ? 1 : -1);
      if (id !== undefined) tabs.select(id);
    } else if (shortcut === "closeTab") {
      const id = shown();
      if (id !== undefined) closing.tab(id);
    } else if (shortcut === "reopenTab") {
      if (!event.repeat) reopening.reopen();
    } else if (shortcut === "nextWaiting") {
      const id = nextWaiting(tabs.board(), tabOrder(tabs.tree()), shown());
      if (id !== undefined) tabs.select(id);
    } else {
      // A held key repeats, and each repeat would start another program.
      if (event.repeat) return;
      const projectId = tabs.shownTab()?.projectId ?? launch.homeProject()?.id;
      if (projectId === undefined) launch.newProject();
      else if (shortcut === "pickTab") launch.newTabIn(projectId);
      else launch.openDefault(projectId);
    }
  };
  onMount(() => {
    // Capture phase, so a shortcut never reaches the terminal as input.
    window.addEventListener("keydown", onShortcut, true);
    // After the shortcuts, which stop a key they answer.
    const unfollow = followTyping(window, () => {
      const id = shown();
      if (id !== undefined && !layerOpen()) inputs.focusers.get(id)?.();
    });
    // The macOS Help menu item sends this, since its keys may never reach the page.
    const fromMenu = listen("show-shortcuts", settingsActions.shortcuts);
    const settings = listen("show-settings", settingsActions.settings);
    const checkUpdates = listen("check-updates", settingsActions.checkUpdates);
    // `claude --resume` in a shell tab named a chat another tab has open, or another account holds.
    const elsewhere = listen<Elsewhere>("chat-elsewhere", (event) => {
      const found = event.payload;
      if (found.kind === "open") {
        if (tabs.tabById(found.tab)) tabs.select(found.tab);
        return;
      }
      const moved = () => {
        setAlert(
          found.tab,
          `Moved. Run claude --resume ${found.id} again to open it here.`,
        );
      };
      const failed = (error: unknown) => {
        setAlert(found.tab, `Could not move the chat: ${String(error)}`);
      };
      setAlert(found.tab, {
        text: found.text,
        action: {
          label: found.moveLabel,
          run: () => {
            setAlert(found.tab, "Moving the chat…");
            takeChat(found.tab, found.from, found.id).then(moved, failed);
          },
        },
      });
      tabs.select(found.tab);
    });
    onCleanup(() => {
      window.removeEventListener("keydown", onShortcut, true);
      unfollow();
      for (const listening of [fromMenu, settings, checkUpdates, elsewhere]) {
        void listening.then((stop) => {
          stop();
        });
      }
    });
  });

  return {
    setup,
    keys,
    updates,
    sidebar,
    /** The number on a tab's row while the numbers show. */
    tabNumber: numberOf,
    inputs,
    tabs,
    closing,
    messaging,
    checklists,
    /** Whether the shown tab's chat has a checklist and notes. */
    listed: (): "no" | "coming" | "yes" => {
      const id = shown();
      if (id === undefined || !hasChecklist(id)) return "no";
      // Words added before a closed tab's own arrive could leave those no room.
      return tabs.comingBack().has(id) ? "coming" : "yes";
    },
    stage,
    launch,
    reopening,
    /** Why the last closed tab didn't come back, once nothing else is open to read it over. */
    reopenFailed: () => (nothingOpen() ? reopening.failed() : undefined),
    prefills,
    limits,
    logins,
    live,
    liveRows: limits.liveRows,
    tasks,
    cacheHints,
    pillMenu,
    setPillMenu,
    linkMenu,
    setLinkMenu,
    sheet,
    setSheet,
    setSidebarMenu,
    settingsActions,
    finding,
    setFinding,
    editing,
    setEditing,
    environmentBusy,
    saveEnvironment,
    otherDialog,
    chatShown,
    /** A chat's state report, passed to everything that waits on what its chat is doing. */
    reportState: (id: TabId, state: LiveState) => {
      prefills.reported(
        id,
        state,
        inputs.typers.has(id)
          ? (text) => {
              inputs.typeLine(id, text);
            }
          : undefined,
      );
      limits.limitReported(id, state);
      inputs.lastState.set(id, state.state);
      cacheHints.reported(id, state);
      if (state.state === "idle") {
        tasks.checkHandoff(id);
        addDirs.send(id, true);
      }
      tabs.notify(id, state);
      tabs.setBoard((b) => reported(b, id, state, shown()));
    },
    heldByQuestion,
    // Typed into the chat's input for the user to send; a shell tab or an ended chat gets nothing.
    typeIntoChat: (text: string) => {
      const id = chatShown();
      if (id === undefined || heldByQuestion(id)) return;
      inputs.typers.get(id)?.(text);
    },
    typeCompact: (id: TabId) => {
      if (heldByQuestion(id)) return;
      const type = inputs.typers.get(id);
      if (!type || inputs.senders.get(id)?.empty() === false) {
        setAlert(id, "Clear the chat's input first, then Type /compact.");
        return;
      }
      // Typed only: compacting is a turn, and only he sends it.
      type("/compact");
      cacheHints.typed(id);
    },
    // The menu's Start a task, which closes the menu first; none for a tab that can't start one.
    startTaskFrom: (id: TabId) =>
      tasks.canStartTask(id)
        ? () => {
            setPillMenu(undefined);
            tasks.setStartingTask(id);
          }
        : undefined,
    // Add to the tab: saved through Edit environment's own path, which types `/add-dir` into a running chat.
    addFolder: (folder: string) => {
      const id = shown();
      const tab = id === undefined ? undefined : tabById(id);
      if (id === undefined || !tab || environmentBusy(id)) return;
      const dirs = tab.launch.spec.dirs ?? [];
      if (tab.launch.spec.cwd === folder || dirs.includes(folder)) return;
      const full = dirsFull(dirs);
      if (full !== undefined) {
        setAlert(id, full);
        return;
      }
      saveEnvironment(id, {
        title: tab.title,
        cwd: tab.launch.spec.cwd,
        dirs: [...dirs, folder],
        env: [],
      }).catch((error: unknown) => {
        setAlert(id, `Could not add the folder: ${String(error)}`);
      });
    },
  };
}

export type AppModel = ReturnType<typeof createAppModel>;
