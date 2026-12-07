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
import type { Tabs } from "./tabsState";
import { setHandoff, type TabId } from "./tree";

/** Start a task from a planner, and a coder tab's handoff back to it. */
export function createTaskFlow(deps: {
  setup: AppSetup;
  tabs: Tabs;
  inputs: ChatInputs;
  prefills: Prefills;
  live: () => LiveView;
}) {
  const { tabs, inputs, prefills, live } = deps;
  const { tree, setTree, tabById, shown } = tabs;
  tabs.whenClosed((id) => {
    prefills.forget(id);
  });
  // The tab whose Start a task dialog is open.
  const [startingTask, setStartingTask] = createSignal<TabId>();
  // A Claude tab in a project with a planner above it, or that is one, can start a task.
  const canStartTask = (id: TabId) => {
    const tab = tabById(id);
    return (
      tab?.launch.program === "claude" && plannerFor(tree(), tab) !== undefined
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
  // Typed in for the user to send; a planner not started or not ready yet gets it once its chat is idle.
  const typeForPlanner = (planner: TabId, text: string) => {
    const typer = inputs.typers.get(planner);
    const up = inputs.lastState.has(planner) && !tabs.ended().has(planner);
    if (typer && up) typer(text);
    else prefills.set(planner, text);
  };
  /** Tells the parent planner where the handoff is: typed in on its own account, the approval popup on another. */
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
        tabs.select(id);
        tabs.split.open(id, target.id);
        if (coder.launch.account?.id === target.launch.account?.id) {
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
      return id !== undefined && tabById(id)?.handoff?.state === "ready"
        ? id
        : undefined;
    },
    /** What a coder tab's menu offers: its ready handoff, or a file to choose. */
    handoffAction: (
      id: TabId,
    ): { label: string; run: () => void } | undefined => {
      const tab = tabById(id);
      const parentId = tab?.parentId ?? null;
      const parent = parentId === null ? undefined : tabById(parentId);
      if (tab?.launch.program !== "claude" || !parent) return undefined;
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
    },
  };
}

export type TaskFlow = ReturnType<typeof createTaskFlow>;
