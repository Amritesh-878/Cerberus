import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";

import { Card } from "./Cards";
import { CodeIcon } from "./icons";
import {
  elapsedText,
  openOutput,
  type RunningTask,
  type TabLive,
} from "./live";
import type { PanelState } from "./panelPrefs";
import {
  clearedOf,
  clearFinished,
  clearPoint,
  shownFinished,
} from "./taskFold";
import type { TabId } from "./tree";
import { Button, IconButton } from "./ui/Button";
import { Fold } from "./ui/Fold";
import { StatusMark } from "./ui/StatusMark";
import { Note } from "./ui/Form";

/** Milliseconds since the epoch, ticking each second so a running task's time moves. */
function createSecondClock() {
  const [now, setNow] = createSignal(Date.now());
  const timer = setInterval(() => setNow(Date.now()), 1000);
  onCleanup(() => {
    clearInterval(timer);
  });
  return now;
}

/** The files the shown chat wrote, newest first; a click shows one in the file pane. */
export function OutputsCard(props: {
  live: TabLive | undefined;
  /** An `agy` runs in the tab. */
  runsAgy: boolean;
  liveOn: boolean;
  state: PanelState;
  /** The file the pane shows, marked in the list. */
  opened?: string;
  onOpenFile: (tab: TabId, path: string) => void;
}) {
  const [failed, setFailed] = createSignal<string>();
  const vsCode = (tab: TabId, path: string) => {
    openOutput(tab, path).then(
      () => {
        setFailed(undefined);
      },
      (error: unknown) => {
        setFailed(`Could not open it: ${String(error)}`);
      },
    );
  };
  const outputs = () => props.live?.outputs ?? [];
  return (
    <Card
      id="outputs"
      title="Outputs"
      meta={outputs().length > 0 ? String(outputs().length) : undefined}
      state={props.state}
    >
      <Show
        when={props.liveOn}
        fallback={<Note>Live cards are off in Settings</Note>}
      >
        <Show
          when={
            silence(props.live, props.runsAgy, "files") === undefined &&
            props.live
          }
          fallback={<Note>{silence(props.live, props.runsAgy, "files")}</Note>}
        >
          {(live) => (
            <For
              each={live().outputs}
              fallback={<Note>No files written yet</Note>}
            >
              {(output) => (
                <div
                  class="card-row output-row"
                  classList={{ opened: props.opened === output.path }}
                >
                  <button
                    type="button"
                    class="output-open"
                    title={output.path}
                    aria-current={
                      props.opened === output.path ? "true" : undefined
                    }
                    onClick={() => {
                      props.onOpenFile(live().tab, output.path);
                    }}
                  >
                    <span class="row-icon">
                      <CodeIcon />
                    </span>
                    <span class="row-text">
                      <span class="row-main">{output.name}</span>
                      <Show when={output.folder}>
                        <span class="row-detail">{output.folder}</span>
                      </Show>
                    </span>
                  </button>
                  <IconButton
                    boxed
                    label={`Open ${output.name} in VS Code`}
                    title="Open in VS Code"
                    onClick={() => {
                      vsCode(live().tab, output.path);
                    }}
                  >
                    <CodeIcon />
                  </IconButton>
                </div>
              )}
            </For>
          )}
        </Show>
        <Show when={failed()}>{(message) => <Note>{message()}</Note>}</Show>
      </Show>
    </Card>
  );
}

function taskName(task: RunningTask): string {
  return task.kind === "unnamed"
    ? "Background task"
    : (task.description ?? task.label);
}

function taskState(task: RunningTask): string {
  if (task.ended === null) return "running";
  return task.exit === null || task.exit === 0
    ? "done"
    : `exit code ${String(task.exit)}`;
}

/** `subagent · Explore · running`; a task with no name yet says only that it runs. */
function taskDetail(task: RunningTask): string {
  const kind =
    task.kind === "subagent" && task.label !== "subagent"
      ? ["subagent", task.label]
      : task.kind === "unnamed"
        ? []
        : [task.label];
  return [...kind, taskState(task)].join(" · ");
}

/** What a card says when the tab's program reports nothing to it, now or ever. */
function silence(
  live: TabLive | undefined,
  runsAgy: boolean,
  things: string,
): string | undefined {
  // Restarting changes nothing for an `agy` that already runs and can't be linked.
  if (live?.untold || (!live && runsAgy)) {
    return `This Antigravity CLI doesn't tell Cerberus its ${things}`;
  }
  return live ? undefined : `Restart the chat to list its ${things}`;
}

/** One background task: what it is, whether it runs, and how long it ran. */
function TaskRow(props: {
  task: RunningTask;
  now: number;
  canType: boolean;
  onType: (text: string) => void;
}) {
  const task = () => props.task;
  return (
    <button
      type="button"
      class="card-row task-row"
      classList={{ done: task().ended !== null }}
      disabled={!props.canType}
      title={
        props.canType
          ? "Types /tasks for you to send"
          : "Open the running chat to see its tasks"
      }
      onClick={() => {
        props.onType("/tasks");
      }}
    >
      <span class="row-icon">
        <StatusMark kind={task().ended === null ? "working" : "idle"} />
      </span>
      <span class="row-text">
        <span class="row-main">{taskName(task())}</span>
        <span class="row-detail">{taskDetail(task())}</span>
      </span>
      <span class="row-meta">
        {elapsedText((task().ended ?? props.now) - task().since)}
      </span>
    </button>
  );
}

/** Reads out each task that starts or ends in the shown tab; its row also holds the time, which changes every second. */
function TaskNews(props: {
  tab: TabId | undefined;
  live: TabLive | undefined;
}) {
  // A new object each time, so two tasks in a row with the same words are both read.
  const [news, setNews] = createSignal<{ text: string }>();
  let last: { tab: TabId | undefined; seen: Set<string> } | undefined;
  createEffect(() => {
    const tab = props.tab;
    const live = props.live;
    const all = [...(live?.tasks ?? []), ...(live?.done ?? [])].map((task) => ({
      key: `${task.id} ${String(task.ended !== null)}`,
      text: `${taskName(task)}: ${taskState(task)}`,
    }));
    const before = last?.tab === tab ? last?.seen : undefined;
    last = live && { tab, seen: new Set(all.map((task) => task.key)) };
    // What a tab already had when it is opened is no news.
    const fresh = before ? all.filter((task) => !before.has(task.key)) : [];
    if (!before) setNews(undefined);
    else if (fresh.length > 0)
      setNews({ text: fresh.map((task) => task.text).join(", ") });
  });
  return (
    <p class="card-said" role="status">
      <Show when={news()} keyed>
        {(said) => <span>{said.text}</span>}
      </Show>
    </p>
  );
}

/** The shown chat's background shells and subagents: running ones on top, finished ones folded under a count. */
export function TasksCard(props: {
  /** The shown tab, which a Clear finished belongs to. */
  tab: TabId | undefined;
  live: TabLive | undefined;
  /** An `agy` runs in the tab. */
  runsAgy: boolean;
  liveOn: boolean;
  state: PanelState;
  /** The shown chat can be typed into, so a row can offer Claude Code's own `/tasks` view. */
  canType: boolean;
  onType: (text: string) => void;
}) {
  const now = createSecondClock();
  const [open, setOpen] = createSignal(false);
  // Newest first.
  const running = () => (props.live?.tasks ?? []).slice().reverse();
  const finished = () =>
    shownFinished(
      props.live?.done ?? [],
      props.live?.finished ?? 0,
      clearedOf(props.tab),
    );
  const quiet = () => silence(props.live, props.runsAgy, "tasks");
  const some = () => running().length > 0 || finished().count > 0;
  return (
    <Card
      id="tasks"
      title="Background tasks"
      meta={
        running().length > 0 ? `${String(running().length)} running` : undefined
      }
      state={props.state}
    >
      <TaskNews tab={props.tab} live={props.live} />
      <Show
        when={props.liveOn}
        fallback={<Note>Live cards are off in Settings</Note>}
      >
        {/* The status line counts the commands even when no hook tells more of them. */}
        <Show
          when={quiet() === undefined || some()}
          fallback={<Note>{quiet()}</Note>}
        >
          <Show when={some()} fallback={<Note>None yet</Note>}>
            <For each={running()}>
              {(task) => (
                <TaskRow
                  task={task}
                  now={now()}
                  canType={props.canType}
                  onType={props.onType}
                />
              )}
            </For>
            <Show when={finished().count > 0}>
              <div class="task-fold">
                <Fold
                  class="token-fold"
                  open={open()}
                  onToggle={() => setOpen((was) => !was)}
                >
                  {finished().count} finished
                </Fold>
                <span class="spacer" />
                <Button
                  size="small"
                  title="Hides the tasks finished so far, in Cerberus only"
                  onClick={() => {
                    const tab = props.tab;
                    const live = props.live;
                    if (tab === undefined || !live) return;
                    clearFinished(tab, clearPoint(live.done, live.finished));
                  }}
                >
                  Clear finished
                </Button>
              </div>
              <Show when={open()}>
                <For each={finished().rows}>
                  {(task) => (
                    <TaskRow
                      task={task}
                      now={now()}
                      canType={props.canType}
                      onType={props.onType}
                    />
                  )}
                </For>
                <Show when={finished().count > finished().rows.length}>
                  <Note faint>Showing the last {finished().rows.length}</Note>
                </Show>
              </Show>
            </Show>
            <Show when={quiet()}>
              <Note>
                This Antigravity CLI doesn't tell Cerberus more about its tasks
              </Note>
            </Show>
          </Show>
        </Show>
      </Show>
    </Card>
  );
}
