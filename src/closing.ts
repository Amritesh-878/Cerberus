import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createEffect, createSignal, onCleanup, onMount } from "solid-js";

import { type Platform, PLATFORM } from "./keys";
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
  /** The system didn't say whether the shell runs one. */
  unchecked: boolean;
  /** The chat doesn't report its background tasks, so there may be some. */
  unseen: boolean;
  /** For the core alone, which tells by them what began since. */
  marks: string[];
  /** For the core alone: whether anything was typed in the shell since. */
  line: [session: number, typed: number] | null;
}

/** One look at what a close would end; `work` is null when the core could not say. */
interface Checked {
  check: number;
  work: TabWork[] | null;
  /** For the window: the running services that the next start won't bring back. */
  services: string[];
}

export type ClosingWhat =
  | { kind: "tab"; id: TabId }
  /** Resume chat, which ends the shell the tab runs since its chat ended. */
  | { kind: "resume"; id: TabId }
  | { kind: "project"; id: ProjectId }
  | { kind: "window"; check: number };

interface Question {
  what: ClosingWhat;
  /** `undefined` when the core could not say. */
  work: TabWork[] | undefined;
  /** The names of the services that would stop for good. */
  services: readonly string[];
  end: () => void;
}

/** What each of `tabs` with something under way would lose if it ended now. */
function tabsWork(tabs: readonly TabId[]): Promise<TabWork[]> {
  return invoke<TabWork[]>("tabs_work", { tabs });
}

/** What ending the tab now would end, in words; `undefined` when nothing runs. */
export function endsNow(tab: TabId): Promise<string | undefined> {
  return tabsWork([tab]).then(
    ([work]) => work && workText(work),
    (error: unknown) => {
      console.error("could not read what the tab runs:", error);
      return "Cerberus couldn't check what is running.";
    },
  );
}

/** Null when Keep open or a newer question came before the answer. */
function closeCheck(tabs: readonly TabId[]): Promise<Checked | null> {
  return invoke<Checked | null>("close_check", { tabs });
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
  if (work.unchecked)
    parts.push("Cerberus couldn't check whether a command is running.");
  if (work.unseen)
    parts.push("Cerberus can't see whether it has background tasks.");
  return parts.join(" ");
}

/** What a yes does, for the question's last line. */
export function endsText(
  kind: ClosingWhat["kind"],
  work: readonly TabWork[],
  platform: Platform = PLATFORM,
): string {
  if (kind === "resume") return "Resuming ends what is running.";
  const ends = "Closing ends what is running.";
  // A quit needs everything gone, and on macOS and Linux a program that shuts down has no limit.
  const slowly =
    platform === "other" &&
    kind !== "window" &&
    work.some((one) => one.command || one.unchecked);
  return slowly ? `${ends} Programs get a few seconds to shut down.` : ends;
}

/** The services that closing the window stops, in one sentence. */
export function servicesText(names: readonly string[]): string {
  const [first = "", ...rest] = names;
  const all =
    rest.length === 0
      ? first
      : `${[first, ...rest.slice(0, -1)].join(", ")} and ${rest.slice(-1).join("")}`;
  return `${all} ${rest.length === 0 ? "is" : "are"} still running.`;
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
    ...count(
      work.filter((w) => w.unchecked).length,
      "shell tab Cerberus couldn't check",
      "shell tabs Cerberus couldn't check",
    ),
  ];
  return parts.length === 0 ? undefined : parts.join(", ");
}

/** Every way to close a tab, a project or the window, and Resume chat: at once when nothing runs, else after one question. */
export function createClosing(
  tabs: Tabs,
  /** Saves what is typed and not saved yet; never rejects. */
  saveTyped: () => Promise<void>,
) {
  const [question, setQuestion] = createSignal<Question>();
  // The tab check whose answer still counts; a second press meanwhile is the same close.
  let looking: symbol | undefined;
  // The core numbers every check: none up to `kept`, or older than `asked`, has any more say.
  let kept = 0;
  let asked = 0;
  let toldCore: Promise<void> = Promise.resolve();

  const show = (now: Question, check: number) => {
    asked = check;
    looking = undefined;
    setQuestion(now);
  };

  /** Runs `act` unless Keep open or a newer question came after the check started. */
  const ifCurrent = async (check: number, act: () => void): Promise<void> => {
    // Only the core knows which checks had started when Keep open was chosen.
    let heard;
    do {
      heard = toldCore;
      await heard;
    } while (heard !== toldCore);
    if (check > kept && check >= asked) act();
  };

  const ask = (
    what: ClosingWhat,
    ids: readonly TabId[],
    end: () => void,
    idle: () => void = end,
  ) => {
    if (looking) return;
    const mine = Symbol("check");
    looking = mine;
    closeCheck(ids)
      .then(
        async (checked) => {
          if (!checked) return;
          await ifCurrent(checked.check, () => {
            if (looking !== mine) return;
            if (checked.work?.length === 0) idle();
            else {
              show(
                { what, work: checked.work ?? undefined, services: [], end },
                checked.check,
              );
            }
          });
        },
        (error: unknown) => {
          console.error("could not read what the tabs run:", error);
          if (looking === mine)
            setQuestion({ what, work: undefined, services: [], end });
        },
      )
      .finally(() => {
        if (looking === mine) looking = undefined;
      });
  };

  onMount(() => {
    const listening = listen<Checked>("window-close", ({ payload }) => {
      const { check, work, services } = payload;
      const end = () => {
        invoke("window_close_now", { check }).catch((error: unknown) => {
          console.error("could not close the window:", error);
        });
      };
      void ifCurrent(check, () => {
        if (work?.length === 0 && services.length === 0) end();
        else {
          const what = { kind: "window", check } as const;
          show({ what, work: work ?? undefined, services, end }, check);
        }
      });
    });
    // The core asks before anything that ends the app, and goes on without an answer after a moment.
    const saving = listen<number>("save-typed", ({ payload: save }) => {
      saveTyped()
        .then(() => invoke("typed_saved", { save }))
        .catch((error: unknown) => {
          console.error("could not say that what was typed is saved:", error);
        });
    });
    onCleanup(() => {
      for (const heard of [listening, saving])
        void heard.then((stop) => {
          stop();
        });
    });
  });

  const gone = ({ what }: Question) =>
    (what.kind === "tab" && !tabs.tabById(what.id)) ||
    (what.kind === "resume" && !tabs.endedHere(what.id)) ||
    (what.kind === "project" &&
      !tabs.tree().projects.some((p) => p.id === what.id));

  // Dropped, not only hidden: what it says was true of that moment, and it must not come back later.
  createEffect(() => {
    const now = question();
    if (now && gone(now)) setQuestion(undefined);
  });

  return {
    /** The question on screen; one about a tab or project that has gone since asks nothing. */
    question: () => {
      const now = question();
      return now && !gone(now) ? now : undefined;
    },
    keep: () => {
      setQuestion(undefined);
      looking = undefined;
      toldCore = toldCore
        .then(() => invoke<number>("close_kept"))
        .then(
          (check) => {
            kept = check;
          },
          (error: unknown) => {
            console.error("could not say the tabs are kept:", error);
          },
        );
    },
    end: () => {
      const now = question();
      setQuestion(undefined);
      now?.end();
    },
    /** The window's question is on screen; without this the next close goes through, as the page may be stuck. */
    windowAsked: (check: number) => {
      invoke("window_close_shown", { check }).catch((error: unknown) => {
        console.error("could not say the question is shown:", error);
      });
    },
    tab: (id: TabId) => {
      ask({ kind: "tab", id }, [id], () => {
        tabs.close(id);
      });
    },
    resume: (id: TabId) => {
      ask({ kind: "resume", id }, [id], () => {
        // A chat started by hand meanwhile runs there now, and a resume would end it.
        if (tabs.endedHere(id)) tabs.resume(id);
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
