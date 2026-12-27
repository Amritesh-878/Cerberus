import {
  createEffect,
  createMemo,
  createSignal,
  For,
  Index,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";

import { backdropDismiss } from "./backdrop";
import {
  type AccountId,
  preselectedAccount,
  type Profiles,
  statusText,
} from "./accounts";
import { AccountTag } from "./AccountTag";
import { ProgramIcon } from "./icons";
import { type NewTabEntry, pickerEntries } from "./newTabs";
import { type Anchor, placeBox, type Side } from "./place";
import type { ProgramChoice } from "./pty";
import type { Statuses } from "./statuses";
import { keepInside } from "./ShortcutsSheet";
import { installed, isOtherCli } from "./tab";
import type { Project, ProjectId, TabId, TreeTab } from "./tree";
import { Button } from "./ui/Button";

const WIDTH = 280;

export interface Launch {
  choice: ProgramChoice;
  accountId: AccountId | null;
  parentId: TabId | null;
}

export function NewTab(props: {
  /** The project the box opened for; `projects` are the ones it can change to. */
  project: Project;
  projects: Project[];
  planners: (project: ProjectId) => TreeTab[];
  profiles: Profiles;
  programs: ProgramChoice[] | undefined;
  programsError: unknown;
  statuses: Statuses;
  anchor: Anchor | undefined;
  side: Side;
  onLaunch: (project: ProjectId, launch: Launch) => void;
  onDismiss: () => void;
}) {
  const [accountId, setAccountId] = createSignal(
    untrack(() => preselectedAccount(props.profiles)),
  );
  const [parentId, setParentId] = createSignal<TabId | null>(null);
  const [picked, setPicked] = createSignal<ProjectId>();
  const others = () => props.projects.filter((p) => p.id !== props.project.id);
  const project = () =>
    others().find((p) => p.id === picked()) ?? props.project;
  const claude = () => installed(props.programs ?? [], "claude");
  const claudeChoice = () => props.programs?.find((p) => p.id === "claude");
  const missingClis = () =>
    (props.programs ?? []).filter(
      (p) => isOtherCli(p.id) && p.program === null && p.installCommand,
    );
  const entries = createMemo((): NewTabEntry[] =>
    pickerEntries(props.profiles, props.programs),
  );
  const [height, setHeight] = createSignal(0);
  const [viewport, setViewport] = createSignal({
    width: innerWidth,
    height: innerHeight,
  });
  const position = () => {
    const place = placeBox(
      props.anchor,
      { width: WIDTH, height: height() },
      viewport(),
      props.side,
    );
    return { left: `${String(place.left)}px`, top: `${String(place.top)}px` };
  };
  const launch = (entry: NewTabEntry | undefined) => {
    if (entry)
      props.onLaunch(project().id, {
        choice: entry.choice,
        accountId: accountId(),
        parentId: parentId(),
      });
  };
  const rows = () => [
    ...(box?.querySelectorAll<HTMLButtonElement>(".menu-item") ?? []),
  ];
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Tab") {
      if (box && keepInside(box, event)) event.preventDefault();
      return;
    }
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    // The project list keeps its own arrows, and Enter there opens the first program as the mark beside it says.
    if (event.target instanceof HTMLSelectElement) {
      if (event.key !== "Enter" || event.repeat) return;
      event.preventDefault();
      launch(entries()[0]);
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const items = rows();
    const at = items.findIndex((item) => item === document.activeElement);
    const next = event.key === "ArrowDown" ? at + 1 : at < 0 ? -1 : at - 1;
    items.at(next % items.length)?.focus();
  };

  let box: HTMLDivElement | undefined;
  onMount(() => {
    const onResize = () => {
      setViewport({ width: innerWidth, height: innerHeight });
    };
    window.addEventListener("resize", onResize);
    // Measured once drawn, so a box near the bottom moves up to stay in the window.
    const observer = new ResizeObserver(() => {
      setHeight(box?.offsetHeight ?? 0);
    });
    if (box) observer.observe(box);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") props.onDismiss();
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      observer.disconnect();
      window.removeEventListener("resize", onResize);
    });
    if (entries().length === 0)
      box?.querySelector<HTMLElement>("button, select")?.focus();
  });
  // Also when programs load after the box opens, so Enter always opens the first.
  const listed = createMemo(() => entries().length > 0);
  createEffect(() => {
    if (listed()) rows()[0]?.focus();
  });

  return (
    <div
      class="popover-backdrop"
      {...backdropDismiss(() => {
        props.onDismiss();
      })}
    >
      <div
        class="popover menu new-tab"
        ref={(el) => {
          box = el;
        }}
        role="dialog"
        aria-label={`New tab in ${project().name}`}
        style={position()}
        onKeyDown={onKeyDown}
      >
        <p class="menu-title">
          New tab in{" "}
          <Show
            when={others().length > 0}
            fallback={<strong>{project().name}</strong>}
          >
            <select
              class="menu-project"
              aria-label="Project"
              onChange={(event) => {
                setPicked(Number(event.currentTarget.value));
                // Planners belong to one project, so the place starts over.
                setParentId(null);
              }}
            >
              <For each={[props.project, ...others()]}>
                {(option) => (
                  <option
                    value={option.id}
                    selected={option.id === project().id}
                  >
                    {option.name}
                  </option>
                )}
              </For>
            </select>
          </Show>
        </p>
        <Show when={props.profiles.accounts.length > 0}>
          <p class="menu-label">Account</p>
          <div class="choices">
            <For each={props.profiles.accounts}>
              {(account) => (
                <Button
                  size="small"
                  aria-pressed={accountId() === account.id}
                  title={statusText(props.statuses.get(account.id))}
                  onClick={() => setAccountId(account.id)}
                >
                  <AccountTag id={account.id} color={account.color} />
                  {account.name}
                </Button>
              )}
            </For>
          </div>
        </Show>
        <Show when={props.planners(project().id).length > 0}>
          <p class="menu-label">Place</p>
          <div class="choices">
            <Button
              size="small"
              aria-pressed={parentId() === null}
              onClick={() => setParentId(null)}
            >
              On its own
            </Button>
            <For each={props.planners(project().id)}>
              {(planner) => (
                <Button
                  size="small"
                  aria-pressed={parentId() === planner.id}
                  onClick={() => setParentId(planner.id)}
                >
                  Under {planner.title}
                </Button>
              )}
            </For>
          </div>
        </Show>
        <hr class="menu-sep" />
        {/* Rows keep their buttons when the programs are listed again, so the focused one keeps focus. */}
        <Index each={entries()}>
          {(entry, at) => (
            <button
              type="button"
              class="menu-item"
              aria-label={entry().label}
              onClick={() => {
                launch(entry());
              }}
            >
              <ProgramIcon program={entry().choice.id} />
              <span class="menu-text">{entry().label}</span>
              <Show when={at === 0}>
                <span class="menu-key">Enter</span>
              </Show>
            </button>
          )}
        </Index>
        <Show when={!props.programs && props.programsError === undefined}>
          <p class="menu-note-line">Looking for programs…</p>
        </Show>
        <Show when={props.programs && !claude()}>
          <InstallNote
            label="Claude Code"
            choice={claudeChoice()}
            programs={props.programs ?? []}
          />
        </Show>
        <Show when={missingClis().length > 0}>
          <details class="menu-install">
            <summary>
              Install{" "}
              {missingClis()
                .map((p) => p.label)
                .join(" or ")}
            </summary>
            <For each={missingClis()}>
              {(choice) => (
                <InstallNote
                  label={choice.label}
                  choice={choice}
                  programs={props.programs ?? []}
                />
              )}
            </For>
          </details>
        </Show>
        <Show when={props.programsError !== undefined}>
          <p class="menu-note-line error">
            Could not list programs: {String(props.programsError)}
          </p>
        </Show>
      </div>
    </div>
  );
}

function InstallNote(props: {
  label: string;
  choice: ProgramChoice | undefined;
  programs: ProgramChoice[];
}) {
  const shellLabel = () =>
    props.programs.find((p) => p.id === props.choice?.installShell)?.label ??
    "a shell";
  return (
    <>
      <p class="menu-note-line">
        {props.label} isn't installed. {props.choice?.searched}
      </p>
      <Show when={props.choice?.installCommand}>
        {(command) => (
          <p class="menu-note-line">
            To install it, run <code class="menu-command">{command()}</code> in{" "}
            {shellLabel()}.
          </p>
        )}
      </Show>
    </>
  );
}
