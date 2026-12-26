import { createEffect, createSignal, on, untrack } from "solid-js";

import type { AppSetup } from "./appSetup";
import type { ChatInputs } from "./chatInput";
import {
  handoffMessage,
  handoffOffer,
  handoffWritten,
  newestMarkdown,
  pickHandoff,
} from "./handoff";
import type { LiveView } from "./live";
import { sendWarning } from "./notify";
import { plannerFor, type Prefills } from "./startTask";
import { runsChat } from "./tab";
import type { Tabs } from "./tabsState";
import { setHandoff, type TabId, type TreeTab } from "./tree";

/** Start a task from a planner, and a coder tab's handoff back to it. */
export function createTaskFlow(deps: {
  setup: AppSetup;
  tabs: Tabs;
  inputs: ChatInputs;
  prefills: Prefills;
  live: () => LiveView;
  /** Tabs whose chat is on its way to another account. */
  moving: () => ReadonlyMap<TabId, string>;
}) {
  const { tabs, inputs, prefills, live } = deps;
  const { tree, setTree, tabById, shown } = tabs;
  tabs.whenClosed((id) => {
    prefills.forget(id);
  });
  // The tab whose Start a task dialog is open.
  const [startingTask, setStartingTask] = createSignal<TabId>();
  // A planner, or a Claude or Antigravity tab under one, can start a task.
  const canStartTask = (id: TabId) => {
    const tab = tabById(id);
    return (
      tab !== undefined &&
      runsChat(tab.launch.program) &&
      plannerFor(tree(), tab) !== undefined
    );
  };

  // A coder tab's handoff: checked when its chat writes or goes idle, never by reading the file's content.
  const handoffAsking = new Set<TabId>();
  const handoffAgain = new Set<TabId>();
  const handoffNotice = (id: TabId) => {
    const tab = tabById(id);
    if (!tab || shown() === id || !deps.setup.alertsSetting.on()) return;
    const project = tree().projects.find((p) => p.id === tab.projectId)?.name;
    sendWarning(
      {
        title: project === undefined ? tab.title : `${tab.title} · ${project}`,
        body: "Handoff ready",
      },
      id,
    );
  };
  const checkHandoff = (id: TabId) => {
    const handoff = tabById(id)?.handoff;
    if (handoff?.state !== "working") return;
    // One ask at a time per tab; a trigger meanwhile asks once more after it.
    if (handoffAsking.has(id)) {
      handoffAgain.add(id);
      return;
    }
    handoffAsking.add(id);
    const settled = () => {
      handoffAsking.delete(id);
      if (handoffAgain.delete(id)) checkHandoff(id);
    };
    handoffWritten(id, handoff.file, handoff.since).then(
      (written) => {
        const now = tabById(id)?.handoff;
        if (written && now?.state === "working" && now.file === handoff.file) {
          setTree(setHandoff(tree(), id, { ...now, state: "ready" }));
          handoffNotice(id);
        }
        settled();
      },
      (error: unknown) => {
        console.error("could not check the handoff file:", error);
        settled();
      },
    );
  };
  // Each tab's newest written file seen, so a live update that wrote nothing new asks nothing.
  const outputSeen = new Map<TabId, string>();
  createEffect(
    on(
      () => live().tabs,
      (all) => {
        for (const t of all) {
          const newest = t.outputs[0];
          if (!newest) continue;
          const mark = `${newest.path}|${String(newest.at)}`;
          if (outputSeen.get(t.tab) === mark) continue;
          outputSeen.set(t.tab, mark);
          checkHandoff(t.tab);
        }
      },
    ),
  );
  // A handoff written while Cerberus was closed is found once the saved tabs are in.
  createEffect(
    on(tabs.restored, (done) => {
      if (done) for (const t of untrack(tree).tabs) checkHandoff(t.id);
    }),
  );
  const [handoffFailed, setHandoffFailed] = createSignal<string>();
  // Typed in for the user to send; a planner that isn't ready, has stopped or is moving accounts gets it once its chat is idle.
  const typeForPlanner = (planner: TabId, text: string) => {
    const last = inputs.lastState.get(planner);
    // Text typed while the chat waits for an answer would land on its question.
    const ready =
      tabById(planner)?.launch.program === "agy"
        ? last === "idle"
        : last !== undefined && last !== "asking";
    // A stopped or moving pane keeps its typer and last state, though nothing there reads them.
    const up = ready && tabs.isRunning(planner) && !deps.moving().has(planner);
    if (inputs.typers.has(planner) && up) inputs.typeLine(planner, text);
    else prefills.set(planner, text);
  };
  // A shell left by a typed chat that saved nothing has no chat to tell; an ended chat can still be resumed.
  const hasChat = (planner: TreeTab | undefined) =>
    planner !== undefined && runsChat(planner.launch.program);
  /** Tells the parent planner where the handoff is: typed in when either is on Antigravity or both share an account, else the approval popup. */
  const sendHandoff = (id: TabId, file: string) => {
    const tab = tabById(id);
    const parentId = tab?.parentId ?? null;
    const planner = parentId === null ? undefined : tabById(parentId);
    if (!tab || !planner) return;
    const known = tab.handoff?.file === file ? tab.handoff : undefined;
    handoffMessage(tab.launch.spec.cwd ?? "", file, known?.taskId ?? null)
      .then(async (message) => {
        // Read again: the planner may have closed, or the coder moved, while the core looked for the PR.
        const coder = tabById(id);
        if (!coder) return;
        const target =
          coder.parentId === planner.id ? tabById(planner.id) : undefined;
        if (!target) {
          setHandoffFailed("The planner tab closed");
          return;
        }
        if (!hasChat(target)) {
          setHandoffFailed("The planner tab has no chat to send it to");
          return;
        }
        tabs.select(id);
        tabs.split.open(id, target.id);
        // An Antigravity chat has no account to link, so the popup could never deliver from or to it.
        if (
          coder.launch.program === "agy" ||
          target.launch.program === "agy" ||
          coder.launch.account?.id === target.launch.account?.id
        ) {
          typeForPlanner(target.id, message.text);
        } else {
          await handoffOffer(id, target.id, message.text);
        }
        if (tabById(id)) {
          setTree(
            setHandoff(tree(), id, {
              taskId: message.taskId,
              file,
              since: known?.since ?? Date.now(),
              state: "sent",
            }),
          );
        }
      })
      .catch((error: unknown) => {
        setHandoffFailed(String(error));
      });
  };
  // A tab started by hand names its handoff here, starting at the newest Markdown its chat wrote.
  const chooseHandoff = (id: TabId) => {
    const tab = tabById(id);
    const outputs = live().tabs.find((t) => t.tab === id)?.outputs ?? [];
    const from =
      newestMarkdown(outputs) ??
      tab?.handoff?.file ??
      tab?.launch.spec.cwd ??
      undefined;
    pickHandoff(from).then(
      (file) => {
        if (file !== null) sendHandoff(id, file);
      },
      (error: unknown) => {
        setHandoffFailed(String(error));
      },
    );
  };

  /** What a coder tab's menu offers: its ready handoff, or a file to choose. */
  const handoffAction = (
    id: TabId,
  ): { label: string; run: () => void } | undefined => {
    const tab = tabById(id);
    const parentId = tab?.parentId ?? null;
    const parent = parentId === null ? undefined : tabById(parentId);
    if (!tab || !runsChat(tab.launch.program) || !hasChat(parent))
      return undefined;
    const handoff = tab.handoff;
    if (handoff && handoff.state !== "working") {
      return {
        label:
          handoff.state === "sent"
            ? "Send to planner again"
            : "Send to planner",
        run: () => {
          sendHandoff(id, handoff.file);
        },
      };
    }
    return {
      label: "Send handoff…",
      run: () => {
        chooseHandoff(id);
      },
    };
  };

  return {
    startingTask,
    setStartingTask,
    canStartTask,
    checkHandoff,
    sendHandoff,
    handoffFailed,
    setHandoffFailed,
    // The shown tab's handoff, once ready, for the bar's Send to planner.
    readyHandoff: () => {
      const id = shown();
      return id !== undefined &&
        tabById(id)?.handoff?.state === "ready" &&
        handoffAction(id)
        ? id
        : undefined;
    },
    handoffAction,
  };
}

export type TaskFlow = ReturnType<typeof createTaskFlow>;
