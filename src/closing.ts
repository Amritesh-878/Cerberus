import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createSignal, onCleanup, onMount } from "solid-js";

import type { Tabs } from "./tabsState";
import type { ProjectId, TabId } from "./tree";

/** What ending one tab would end, as the core sees it. */
export interface TabWork {
  tab: TabId;
  chat: "working" | "asking" | null;
  /** Background commands and subagents of the tab's chat. */
  tasks: number;
  /** A shell tab runs a command. */
  command: boolean;
  /** The chat doesn't report its background tasks, so there may be some. */
  unseen: boolean;
}

export type ClosingWhat =
  | { kind: "tab"; id: TabId }
  | { kind: "project"; id: ProjectId }
  | { kind: "window" };

interface Question {
  what: ClosingWhat;
  /** `undefined` when the core could not say. */
  work: TabWork[] | undefined;
  end: () => void;
}

function tabsWork(tabs: readonly TabId[]): Promise<TabWork[]> {
  return invoke<TabWork[]>("tabs_work", { tabs });
}

function tasksText(tasks: number): string {
  return tasks === 1
    ? "1 background task is still running."
    : `${String(tasks)} background tasks are still running.`;
}

/** What one tab has under way, a sentence each. */
export function workText(work: TabWork): string {
  const parts: string[] = [];
  if (work.chat === "working") parts.push("The chat is still working.");
  if (work.chat === "asking")
    parts.push("The chat is waiting for your answer.");
  if (work.tasks > 0) parts.push(tasksText(work.tasks));
  if (work.command) parts.push("A command is still running.");
  if (work.unseen)
    parts.push("Cerberus can't see whether it has background tasks.");
  return parts.join(" ");
}

/** The same over every tab, for a question that names none: "1 chat still working, 2 background tasks". */
export function workSummary(work: readonly TabWork[]): string | undefined {
  const count = (n: number, one: string, many: string) =>
    n === 0 ? [] : [`${String(n)} ${n === 1 ? one : many}`];
  const chats = (state: TabWork["chat"]) =>
    work.filter((w) => w.chat === state).length;
  const parts = [
    ...count(chats("working"), "chat still working", "chats still working"),
    ...count(
      chats("asking"),
      "chat waiting for your answer",
      "chats waiting for your answer",
    ),
    ...count(
      work.reduce((sum, w) => sum + w.tasks, 0),
      "background task",
      "background tasks",
    ),
    ...count(
      work.filter((w) => w.command).length,
      "command in a shell tab",
      "commands in shell tabs",
    ),
  ];
  return parts.length === 0 ? undefined : parts.join(", ");
}

/** Every way to close a tab, a project or the window: at once when nothing runs, else after one question. */
export function createClosing(tabs: Tabs) {
  const [question, setQuestion] = createSignal<Question>();
  // A second press while the core looks is the same close.
  let looking = false;
  const ask = (
    what: ClosingWhat,
    ids: readonly TabId[],
    end: () => void,
    idle: () => void = end,
  ) => {
    if (looking) return;
    looking = true;
    tabsWork(ids)
      .then(
        (work) => {
          if (work.length === 0) idle();
          else setQuestion({ what, work, end });
        },
        (error: unknown) => {
          console.error("could not read what the tabs run:", error);
          setQuestion({ what, work: undefined, end });
        },
      )
      .finally(() => {
        looking = false;
      });
  };

  onMount(() => {
    const listening = listen<TabWork[]>("window-close", ({ payload }) => {
      setQuestion({
        what: { kind: "window" },
        work: payload,
        end: () => {
          invoke("window_close_now").catch((error: unknown) => {
            console.error("could not close the window:", error);
          });
        },
      });
    });
    onCleanup(() => {
      void listening.then((stop) => {
        stop();
      });
    });
  });

  const gone = ({ what }: Question) =>
    (what.kind === "tab" && !tabs.tabById(what.id)) ||
    (what.kind === "project" &&
      !tabs.tree().projects.some((p) => p.id === what.id));

  return {
    /** The question on screen; one about a tab or project that has gone since asks nothing. */
    question: () => {
      const now = question();
      return now && !gone(now) ? now : undefined;
    },
    keep: () => {
      setQuestion(undefined);
    },
    end: () => {
      const now = question();
      setQuestion(undefined);
      now?.end();
    },
    /** The window's question is on screen; without this the next close goes through, as the page may be stuck. */
    windowAsked: () => {
      invoke("window_close_shown").catch((error: unknown) => {
        console.error("could not say the question is shown:", error);
      });
    },
    tab: (id: TabId) => {
      ask({ kind: "tab", id }, [id], () => {
        tabs.close(id);
      });
    },
    /** `idle` runs instead of the removal when nothing would end, for a caller with a question of its own. */
    project: (id: ProjectId, idle?: () => void) => {
      const ids = tabs
        .tree()
        .tabs.filter((t) => t.projectId === id)
        .map((t) => t.id);
      ask(
        { kind: "project", id },
        ids,
        () => {
          tabs.forgetProject(id);
        },
        idle,
      );
    },
  };
}

export type Closing = ReturnType<typeof createClosing>;
