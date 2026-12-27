import {
  createEffect,
  createMemo,
  createSignal,
  For,
  Index,
  onMount,
  Show,
  untrack,
} from "solid-js";

import {
  type AccountId,
  preselectedAccount,
  type Profiles,
  statusText,
} from "./accounts";
import { AccountTag } from "./AccountTag";
import { ProgramIcon } from "./icons";
import { type NewTabEntry, pickerEntries } from "./newTabs";
import type { Anchor, Side } from "./place";
import type { ProgramChoice } from "./pty";
import type { Statuses } from "./statuses";
import { keepInside } from "./ui/Dialog";
import { installed, isOtherCli } from "./tab";
import {
  type Project,
  type ProjectId,
  shownTitle,
  type TabId,
  type TreeTab,
} from "./tree";
import { Button } from "./ui/Button";
import { MenuItem, MenuLine } from "./ui/Menu";
import { Popover } from "./ui/Popover";
import { Note } from "./ui/Form";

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
    if (entries().length === 0)
      box?.querySelector<HTMLElement>("button, select")?.focus();
  });
  // Also when programs load after the box opens, so Enter always opens the first.
  const listed = createMemo(() => entries().length > 0);
  createEffect(() => {
    if (listed()) rows()[0]?.focus();
  });

  return (
    <Popover
      role="dialog"
      label={`New tab in ${project().name}`}
      anchor={props.anchor}
      side={props.side}
      class="new-tab"
      ref={(el) => {
        box = el;
      }}
      onKeyDown={onKeyDown}
      onClose={() => {
        props.onDismiss();
      }}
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
                <option value={option.id} selected={option.id === project().id}>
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
                <span class="cut">{account.name}</span>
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
                <span class="cut">Under {shownTitle(planner)}</span>
              </Button>
            )}
          </For>
        </div>
      </Show>
      <MenuLine />
      {/* Rows keep their buttons when the programs are listed again, so the focused one keeps focus. */}
      <Index each={entries()}>
        {(entry, at) => (
          <MenuItem
            aria-label={entry().label}
            onClick={() => {
              launch(entry());
            }}
            icon={<ProgramIcon program={entry().choice.id} />}
            hint={at === 0 ? "Enter" : undefined}
            role={undefined}
          >
            {entry().label}
          </MenuItem>
        )}
      </Index>
      <Show when={!props.programs && props.programsError === undefined}>
        <Note class="menu-note-line">Looking for programs…</Note>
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
        <Note class="menu-note-line error">
          Could not list programs: {String(props.programsError)}
        </Note>
      </Show>
    </Popover>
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
      <Note class="menu-note-line">
        {props.label} isn't installed. {props.choice?.searched}
      </Note>
      <Show when={props.choice?.installCommand}>
        {(command) => (
          <Note class="menu-note-line">
            To install it, run <code class="menu-command">{command()}</code> in{" "}
            {shellLabel()}.
          </Note>
        )}
      </Show>
    </>
  );
}
