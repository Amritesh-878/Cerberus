import {
  createEffect,
  createMemo,
  createSignal,
  For,
  Index,
  type JSX,
  Match,
  on,
  onCleanup,
  Show,
  Switch,
  untrack,
} from "solid-js";

import {
  type Account,
  type AccountId,
  accountState,
  type Profiles,
  savedColor,
  statusText,
} from "./accounts";
import { AccountTag } from "./AccountTag";
import { type Mark, resetText, waitingText } from "./board";
import { continueTargets, limitShortcut } from "./carry";
import {
  ChevronIcon,
  ClockIcon,
  CloseIcon,
  FolderIcon,
  PeopleIcon,
  PlusIcon,
  ProgramIcon,
  SearchIcon,
  SidebarIcon,
} from "./icons";
import { handoffLine } from "./handoff";
import { keysOf, moveStep, RENAME_KEY } from "./keys";
import { MoveAsk } from "./MoveAsk";
import {
  crossesFolder,
  placeTab,
  projectNudge,
  tabNudge,
  type TabSpot,
} from "./reorder";
import { createSidebarDrag, type DropMark } from "./sidebarDrag";
import type { Statuses } from "./statuses";
import { menuAccount, type MenuPlace, TabMenu } from "./TabMenu";
import { type StageDrag, type TabDragEvents, tabDrag } from "./tabDrag";
import type { TabAccount } from "./tab";
import {
  groups,
  type Group,
  type ProjectId,
  reuseRows,
  type Row,
  type TabId,
  type Tree,
  type TreeTab,
  shownTitle,
} from "./tree";

export function Sidebar(props: {
  tree: Tree;
  /** The Services section, shown above the footer. */
  services?: JSX.Element;
  profiles: Profiles;
  statuses: Statuses;
  active: TabId | undefined;
  mark: (id: TabId) => Mark | undefined;
  running: (id: TabId) => boolean;
  /** The account a tab's chat is moving to, while the move is under way. */
  movingTo: (id: TabId) => string | undefined;
  /** The tab's chat ended, so it runs the shell until Resume chat. */
  ended: (id: TabId) => boolean;
  /** The tab's account was removed, so it runs nothing until its chat moves. */
  removed: (id: TabId) => boolean;
  onContinue: (id: TabId, account: Account) => void;
  /** A coder tab's menu item for its handoff, when it has a planner to send it to. */
  handoffAction?: (id: TabId) => { label: string; run: () => void } | undefined;
  /** Opens Start a task from a tab with no account pill to hold it. */
  startTask?: (id: TabId) => (() => void) | undefined;
  onResume: (id: TabId) => void;
  /** A program other than Claude Code is down in the tab, so its menu offers Start again. */
  canStartAgain: (id: TabId) => boolean;
  onStartAgain: (id: TabId) => void;
  onSelect: (id: TabId) => void;
  onClose: (id: TabId) => void;
  onRename: (id: TabId, title: string) => void;
  /** Names what a project's + opens. */
  newTabLabel: string;
  onNewTab: (projectId: ProjectId) => void;
  onPickTab: (projectId: ProjectId, anchor: DOMRect) => void;
  onRenameProject: (id: ProjectId, name: string) => void;
  /** Asks first when that would end work; else `idle` runs in place of the removal, when given. */
  onRemoveProject: (id: ProjectId, idle?: () => void) => void;
  onNewProject: () => void;
  onAccounts: () => void;
  /** A move from one account to the other crosses organizations, so Claude rereads the chat. */
  crosses: (from: AccountId | undefined, to: Account) => boolean;
  /** Opens the one search over open tabs and every account's chats. */
  onSearch?: () => void;
  /** Setup is running, so only its own tabs show and nothing here can leave it. */
  locked: boolean;
  /** A project picked on the rail, unfolded and scrolled to; `n` repeats a pick of the same one. */
  opened?: { project: ProjectId; n: number };
  onCollapse?: () => void;
  /** Where a tab dragged out of the list goes; absent, a drag only moves it in the list. */
  onDragTab?: (id: TabId) => StageDrag | undefined;
  /** Moves a tab to a spot in the list, dragged or by Alt+Up and Alt+Down. */
  onPlaceTab: (id: TabId, spot: TabSpot) => void;
  /** Moves a project in front of another, or to the end with `null`. */
  onPlaceProject: (id: ProjectId, before: ProjectId | null) => void;
  /** Whether a row's menu is open, so the window's shortcuts wait for it as for any layer. */
  onMenuOpen?: (open: boolean) => void;
}) {
  const [renaming, setRenaming] = createSignal<TabId>();
  const [folded, setFolded] = createSignal<ReadonlySet<ProjectId>>(new Set());
  const [menu, setMenu] = createSignal<{
    tab: TreeTab;
    at: MenuPlace;
    chosen?: Account;
  }>();
  createEffect(() => {
    props.onMenuOpen?.(menu() !== undefined);
  });
  onCleanup(() => {
    props.onMenuOpen?.(false);
  });
  // A removed account's tab cannot resume there; only moving the chat applies.
  const resumable = (id: TabId) => props.ended(id) && !props.removed(id);
  const targetsOf = (tab: TreeTab) =>
    continueTargets(tab, props.profiles.accounts, props.statuses.get);

  // The account's current name, so a rename in Accounts reaches tabs already open.
  const accountOf = (tab: TreeTab): TabAccount | null => {
    const launched = tab.launch.account;
    if (!launched) return null;
    return (
      props.profiles.accounts.find((a) => a.id === launched.id) ?? launched
    );
  };
  // Rows kept across rebuilds, so a late save or a search does not reset a rename in progress.
  const listed = createMemo<Group[]>(
    (previous) => reuseRows(previous, groups(props.tree)),
    [],
  );
  const isFolded = (group: Group) =>
    group.project !== null && folded().has(group.project.id);
  const toggle = (id: ProjectId) => {
    const next = new Set(folded());
    if (!next.delete(id)) next.add(id);
    setFolded(next);
  };

  let aside: HTMLElement | undefined;
  // A move to another project's folder waits for a yes, since the tab's chat stays in its own folder.
  const [asked, setAsking] = createSignal<{
    id: TabId;
    spot: TabSpot;
    project: ProjectId;
    stays: TreeTab;
    folder: string;
  }>();
  // A question whose move would now land elsewhere, after another move, is dropped rather than answered.
  const asking = () => {
    const ask = asked();
    if (!ask) return undefined;
    const next = placeTab(props.tree, ask.id, ask.spot);
    const lands = next.tabs.find((t) => t.id === ask.id)?.projectId;
    return next !== props.tree && lands === ask.project ? ask : undefined;
  };
  const place = (id: TabId, spot: TabSpot) => {
    const next = placeTab(props.tree, id, spot);
    const crossing = crossesFolder(props.tree, next, id);
    if (crossing) {
      setAsking({
        id,
        spot,
        project: crossing.project.id,
        stays: crossing.tab,
        folder: crossing.folder,
      });
    } else if (next !== props.tree) {
      props.onPlaceTab(id, spot);
    }
  };
  const drag = createSidebarDrag({
    tree: () => props.tree,
    stage: (id) => props.onDragTab?.(id),
    onPlaceTab: place,
    onPlaceProject: (id, before) => {
      props.onPlaceProject(id, before);
    },
  });
  const projectMark = (group: Group) =>
    group.project ? drag.projectMark(group.project.id) : undefined;
  const draggingProject = (group: Group) =>
    group.project !== null && drag.draggingProject(group.project.id);
  const headerMarked = (group: Group) =>
    group.project !== null && drag.headerMarked(group.project.id);
  // A row moved by key is redrawn in its new place, so the keyboard follows it there.
  const refocus = (selector: string) => {
    queueMicrotask(() => {
      aside?.querySelector<HTMLElement>(selector)?.focus();
    });
  };
  const nudgeTab = (id: TabId, step: 1 | -1) => {
    const spot = tabNudge(props.tree, id, step);
    if (!spot) return;
    props.onPlaceTab(id, spot);
    refocus(`.tab-row[data-tab="${String(id)}"] .tab-select`);
  };
  const nudgeProject = (id: ProjectId, step: 1 | -1) => {
    const before = projectNudge(props.tree, id, step);
    if (before === undefined) return;
    props.onPlaceProject(id, before);
    refocus(`section[data-project="${String(id)}"] .project-name`);
  };

  createEffect(
    on(
      () => props.opened,
      (pick) => {
        if (!pick) return;
        setFolded((now) => {
          const next = new Set(now);
          next.delete(pick.project);
          return next;
        });
        queueMicrotask(() => {
          document
            .querySelector(`[data-project="${String(pick.project)}"]`)
            ?.scrollIntoView({ block: "nearest" });
        });
      },
    ),
  );

  return (
    <aside
      class="sidebar"
      ref={(el) => {
        aside = el;
        drag.setSidebar(el);
      }}
    >
      <Show when={!props.locked}>
        <div class="sidebar-top">
          <button
            type="button"
            class="search search-open"
            aria-label="Search tabs and chats"
            title="Search tabs and chats (Ctrl+Shift+F)"
            onClick={() => {
              props.onSearch?.();
            }}
          >
            <SearchIcon />
            <span>Search tabs and chats</span>
          </button>
          <Show when={props.onCollapse}>
            <button
              type="button"
              class="icon-button sidebar-collapse"
              aria-label="Collapse the sidebar"
              title="Collapse the sidebar"
              onClick={() => {
                props.onCollapse?.();
              }}
            >
              <SidebarIcon />
            </button>
          </Show>
        </div>
      </Show>
      <nav class="tree" aria-label="Tabs" ref={drag.setList}>
        <Show when={props.locked}>
          <p class="hint tree-empty">
            Your projects and tabs show here once setup is done.
          </p>
        </Show>
        <Index
          each={
            props.locked ? listed().filter((g) => g.project === null) : listed()
          }
        >
          {(group) => (
            <section
              data-project={group().project?.id}
              classList={{
                "drop-before": projectMark(group()) === "before",
                "drop-after": projectMark(group()) === "after",
                dragging: draggingProject(group()),
              }}
            >
              <ProjectHeader
                group={group()}
                folded={isFolded(group())}
                drag={drag.project}
                marked={headerMarked(group())}
                onNudge={nudgeProject}
                tabCount={
                  props.tree.tabs.filter(
                    (t) =>
                      t.projectId !== null &&
                      t.projectId === group().project?.id,
                  ).length
                }
                onToggle={() => {
                  const project = group().project;
                  if (project) toggle(project.id);
                }}
                newTabLabel={props.newTabLabel}
                onNewTab={props.onNewTab}
                onPickTab={props.onPickTab}
                onRename={props.onRenameProject}
                onRemove={props.onRemoveProject}
              />
              <Show
                when={
                  asking()?.project === group().project?.id ? asking() : false
                }
              >
                {(ask) => (
                  <MoveAsk
                    tab={props.tree.tabs.find((t) => t.id === ask().id)}
                    project={group().project?.name ?? ""}
                    stays={ask().stays}
                    folder={ask().folder}
                    onMove={() => {
                      const ready = asking();
                      setAsking(undefined);
                      if (ready) props.onPlaceTab(ready.id, ready.spot);
                    }}
                    onCancel={() => {
                      setAsking(undefined);
                    }}
                  />
                )}
              </Show>
              <Show when={!isFolded(group())}>
                <For each={group().rows}>
                  {(row) => (
                    <TabRow
                      row={row}
                      account={accountOf(row.tab)}
                      tagged={props.profiles.accounts.length > 1}
                      color={
                        row.tab.launch.account
                          ? savedColor(
                              props.profiles,
                              row.tab.launch.account.id,
                            )
                          : undefined
                      }
                      status={(id) => statusText(props.statuses.get(id))}
                      active={props.active === row.tab.id}
                      mark={props.mark(row.tab.id)}
                      ended={props.ended(row.tab.id)}
                      removed={props.removed(row.tab.id)}
                      movingTo={props.movingTo(row.tab.id)}
                      onSendHandoff={props.handoffAction?.(row.tab.id)?.run}
                      shortcut={
                        props.movingTo(row.tab.id) !== undefined
                          ? undefined
                          : limitShortcut(
                              props.mark(row.tab.id),
                              targetsOf(row.tab),
                            )
                      }
                      renaming={renaming() === row.tab.id}
                      drag={() => drag.tab(row.tab.id)}
                      dropMark={drag.tabMark(row.tab.id)}
                      dragging={drag.draggingTab(row.tab.id)}
                      onNudge={(step) => {
                        nudgeTab(row.tab.id, step);
                      }}
                      onMenu={(at) => {
                        if (
                          targetsOf(row.tab).length > 0 ||
                          resumable(row.tab.id) ||
                          props.canStartAgain(row.tab.id) ||
                          props.handoffAction?.(row.tab.id) !== undefined ||
                          props.startTask?.(row.tab.id) !== undefined
                        )
                          setMenu({ tab: row.tab, at });
                      }}
                      onShortcut={(account, at) => {
                        setMenu({ tab: row.tab, at, chosen: account });
                      }}
                      onSelect={() => {
                        props.onSelect(row.tab.id);
                      }}
                      onClose={() => {
                        props.onClose(row.tab.id);
                      }}
                      onStartRename={() => setRenaming(row.tab.id)}
                      onRenamed={(title) => {
                        setRenaming(undefined);
                        if (title !== undefined)
                          props.onRename(row.tab.id, title);
                      }}
                    />
                  )}
                </For>
              </Show>
            </section>
          )}
        </Index>
      </nav>
      <Show when={menu()}>
        {(open) => (
          <TabMenu
            title={shownTitle(open().tab)}
            account={menuAccount(accountOf(open().tab), props.profiles, (id) =>
              accountState(props.profiles, props.statuses.get(id), id),
            )}
            targets={targetsOf(open().tab)}
            running={props.running(open().tab.id)}
            busy={props.movingTo(open().tab.id) !== undefined}
            ended={resumable(open().tab.id)}
            startable={props.canStartAgain(open().tab.id)}
            onStartAgain={() => {
              const id = open().tab.id;
              setMenu(undefined);
              props.onStartAgain(id);
            }}
            onResume={() => {
              const id = open().tab.id;
              setMenu(undefined);
              props.onResume(id);
            }}
            at={open().at}
            chosen={open().chosen}
            onContinue={(account) => {
              const id = open().tab.id;
              setMenu(undefined);
              props.onContinue(id, account);
            }}
            handoff={(() => {
              const action = props.handoffAction?.(open().tab.id);
              return (
                action && {
                  label: action.label,
                  run: () => {
                    setMenu(undefined);
                    action.run();
                  },
                }
              );
            })()}
            onStartTask={(() => {
              const start = props.startTask?.(open().tab.id);
              return (
                start &&
                (() => {
                  setMenu(undefined);
                  start();
                })
              );
            })()}
            onAccounts={() => {
              setMenu(undefined);
              props.onAccounts();
            }}
            crosses={(to) => props.crosses(open().tab.launch.account?.id, to)}
            onDismiss={() => {
              setMenu(undefined);
            }}
          />
        )}
      </Show>
      <Show when={!props.locked}>{props.services}</Show>
      <footer class="sidebar-foot" hidden={props.locked}>
        <button
          type="button"
          class="foot-button"
          onClick={() => {
            props.onNewProject();
          }}
        >
          <FolderIcon /> New project
        </button>
        <button
          type="button"
          class="icon-button"
          aria-label="Accounts"
          title="Accounts"
          onClick={() => {
            props.onAccounts();
          }}
        >
          <PeopleIcon />
        </button>
      </footer>
    </aside>
  );
}

function TabRow(props: {
  row: Row;
  account: TabAccount | null;
  /** Whether the account's tag shows; with one account set up it would tell nothing. */
  tagged: boolean;
  /** The account's saved colour, so a choice in Accounts reaches tabs already open. */
  color: string | undefined;
  status: (id: AccountId) => string;
  active: boolean;
  mark: Mark | undefined;
  ended: boolean;
  removed: boolean;
  movingTo: string | undefined;
  /** Sends the ready handoff; the row's task line becomes a button while one is ready. */
  onSendHandoff: (() => void) | undefined;
  shortcut: Account | undefined;
  renaming: boolean;
  drag: () => TabDragEvents | undefined;
  dropMark: DropMark | undefined;
  dragging: boolean;
  onNudge: (step: 1 | -1) => void;
  onSelect: () => void;
  onClose: () => void;
  onStartRename: () => void;
  onRenamed: (title: string | undefined) => void;
  onMenu: (at: MenuPlace) => void;
  onShortcut: (account: Account, at: MenuPlace) => void;
}) {
  const tab = () => props.row.tab;
  const drag = tabDrag();
  // An ended chat's tab runs the shell, so it shows as one until Resume chat.
  const program = () => (props.ended ? "shell" : tab().launch.program);
  const icon = () => (
    <Show
      when={!props.row.sub}
      fallback={<ProgramIcon program={program()} size={13} />}
    >
      <span class="badge">
        <ProgramIcon program={program()} size={15} />
      </span>
    </Show>
  );

  const resets = () =>
    props.mark?.kind === "limited" && props.mark.resetsAt !== null
      ? resetText(props.mark.resetsAt)
      : undefined;

  return (
    <>
      <div
        class="tab-row"
        data-tab={tab().id}
        onContextMenu={(event) => {
          event.preventDefault();
          props.onMenu({ x: event.clientX, y: event.clientY });
        }}
        classList={{
          sub: props.row.sub,
          last: props.row.last,
          active: props.active,
          done: props.mark?.kind === "done",
          removed: props.removed,
          waiting: props.mark?.kind === "waiting",
          dragging: props.dragging,
          "drop-before": props.dropMark === "before",
          "drop-after": props.dropMark === "after",
          "drop-into": props.dropMark === "into",
        }}
      >
        <Show
          when={props.renaming}
          fallback={
            <button
              type="button"
              class="tab-select"
              aria-current={props.active ? "page" : undefined}
              title="F2 to rename. Drag to move, or onto the chat to split."
              onPointerDown={drag.onPointerDown}
              onPointerMove={(event) => {
                drag.onPointerMove(event, props.drag());
              }}
              onPointerUp={(event) => {
                drag.onPointerUp(event, props.drag());
              }}
              onPointerCancel={(event) => {
                drag.onPointerCancel(event, props.drag());
              }}
              onClick={() => {
                if (!drag.swallowClick()) props.onSelect();
              }}
              onDblClick={() => {
                props.onStartRename();
              }}
              onKeyDown={(event) => {
                if (event.key === RENAME_KEY) props.onStartRename();
                const step = moveStep(event);
                if (step === undefined) return;
                event.preventDefault();
                props.onNudge(step);
              }}
            >
              {icon()}
              <Show when={props.tagged && props.account}>
                {(account) => (
                  <span
                    class="tab-account"
                    role="img"
                    aria-label={accountLabel(account().name, program())}
                    title={`${accountLabel(account().name, program())}\n${props.status(account().id)}`}
                  >
                    <AccountTag
                      faint={program() !== "claude"}
                      name={account().name}
                      id={account().id}
                      color={props.color}
                    />
                  </span>
                )}
              </Show>
              <span class="tab-text">
                <span class="tab-title">{shownTitle(tab())}</span>
              </span>
              <StateMark mark={props.mark} program={tab().launch.program} />
            </button>
          }
        >
          <div class="tab-select">
            {icon()}
            <span class="tab-text">
              <RenameField
                title={tab().title}
                label="Tab name"
                onDone={props.onRenamed}
              />
            </span>
          </div>
        </Show>
        <button
          type="button"
          class="icon-button close"
          aria-label={`Close ${shownTitle(tab())}`}
          title="Close (Ctrl+Shift+W)"
          onClick={() => {
            props.onClose();
          }}
        >
          <CloseIcon />
        </button>
      </div>
      <Show when={props.movingTo}>
        {(to) => (
          <p class="moving-line" classList={{ sub: props.row.sub }}>
            Moving to {to()}…
          </p>
        )}
      </Show>
      <Show when={props.movingTo === undefined && tab().handoff}>
        {(handoff) => (
          <Show
            when={handoff().state === "ready" && props.onSendHandoff}
            fallback={
              <p
                class="handoff-line"
                classList={{
                  sub: props.row.sub,
                  sent: handoff().state === "sent",
                }}
              >
                {handoffLine(handoff())}
              </p>
            }
          >
            {(send) => (
              <button
                type="button"
                class="handoff-line ready"
                classList={{ sub: props.row.sub }}
                title="Tells the planner where the handoff is"
                onClick={() => {
                  send()();
                }}
              >
                {handoffLine(handoff())}
                {" · Send"}
              </button>
            )}
          </Show>
        )}
      </Show>
      <Show when={props.shortcut}>
        {(account) => (
          <button
            type="button"
            class="limit-continue"
            classList={{ sub: props.row.sub }}
            onClick={(event) => {
              const box = event.currentTarget.getBoundingClientRect();
              props.onShortcut(account(), { x: box.left, y: box.bottom + 4 });
            }}
          >
            {resets() === undefined ? "Out" : `Out until ${resets() ?? ""}`}
            {" · move to "}
            {account().name}
          </button>
        )}
      </Show>
    </>
  );
}

/** What the account's tag says; a shell runs no chat, so it says when the account counts. */
function accountLabel(name: string, program: string): string {
  return program === "claude"
    ? `Account: ${name}`
    : `Account: ${name}, used by a claude typed here`;
}

function StateMark(props: { mark: Mark | undefined; program: string }) {
  return (
    <Switch>
      <Match when={props.mark?.kind === "working"}>
        <span
          class="mark working"
          role="img"
          aria-label="Working"
          title="Working"
        />
      </Match>
      <Match when={props.mark?.kind === "waiting" && props.mark}>
        {(mark) => {
          const says = () => waitingText(props.program, mark().asking);
          return (
            <span
              class="mark waiting"
              role="img"
              aria-label={says()}
              title={says()}
            />
          );
        }}
      </Match>
      <Match when={props.mark?.kind === "limited" && props.mark}>
        {(mark) => {
          const at = () => {
            const { resetsAt } = mark();
            return resetsAt === null ? undefined : resetText(resetsAt);
          };
          return (
            <span
              class="mark limited"
              title={
                at() === undefined ? "Out of usage" : `Out until ${at() ?? ""}`
              }
            >
              <ClockIcon />
              {at()}
            </span>
          );
        }}
      </Match>
    </Switch>
  );
}

function ProjectHeader(props: {
  group: Group;
  folded: boolean;
  /** Where the project goes when its header is dragged. */
  drag: (id: ProjectId) => TabDragEvents;
  /** A dragged tab would land at the end of this project. */
  marked: boolean;
  onNudge: (id: ProjectId, step: 1 | -1) => void;
  tabCount: number;
  onToggle: () => void;
  newTabLabel: string;
  onNewTab: (id: ProjectId) => void;
  onPickTab: (id: ProjectId, anchor: DOMRect) => void;
  onRename: (id: ProjectId, name: string) => void;
  onRemove: (id: ProjectId, idle?: () => void) => void;
}) {
  const [renaming, setRenaming] = createSignal(false);
  const [confirming, setConfirming] = createSignal(false);
  const drag = tabDrag();
  const events = () => {
    const project = props.group.project;
    return project ? props.drag(project.id) : undefined;
  };
  let shown = untrack(() => props.group.project?.id);
  // Sections are kept by position, so another project landing here must not inherit an open edit.
  createEffect(
    on(
      () => props.group.project?.id,
      (id) => {
        shown = id;
        setRenaming(false);
        setConfirming(false);
      },
      { defer: true },
    ),
  );
  const tabs = () =>
    `${String(props.tabCount)} tab${props.tabCount === 1 ? "" : "s"}`;

  return (
    <>
      <div class="project" classList={{ "drop-into": props.marked }}>
        <Show
          when={renaming() && props.group.project}
          fallback={
            <button
              type="button"
              class="project-name"
              classList={{ folded: props.folded }}
              aria-expanded={!props.folded}
              title={
                props.group.project
                  ? `${props.group.project.folder}\nDouble-click or F2 to rename. Drag to move.`
                  : undefined
              }
              onPointerDown={drag.onPointerDown}
              onPointerMove={(event) => {
                drag.onPointerMove(event, events());
              }}
              onPointerUp={(event) => {
                drag.onPointerUp(event, events());
              }}
              onPointerCancel={(event) => {
                drag.onPointerCancel(event, events());
              }}
              onClick={() => {
                if (!drag.swallowClick()) props.onToggle();
              }}
              onDblClick={() => {
                if (props.group.project) setRenaming(true);
              }}
              onKeyDown={(event) => {
                const project = props.group.project;
                if (!project) return;
                if (event.key === RENAME_KEY) setRenaming(true);
                const step = moveStep(event);
                if (step === undefined) return;
                event.preventDefault();
                props.onNudge(project.id, step);
              }}
            >
              <ChevronIcon />
              <span>{props.group.project?.name ?? "Setup"}</span>
            </button>
          }
        >
          {(project) => (
            <div class="project-name">
              <ChevronIcon />
              <RenameField
                title={project().name}
                label="Project name"
                onDone={(name) => {
                  const id = project().id;
                  setRenaming(false);
                  if (name !== undefined) props.onRename(id, name);
                }}
              />
            </div>
          )}
        </Show>
        <Show when={props.group.project}>
          {(project) => (
            <>
              <button
                type="button"
                class="icon-button add"
                aria-label={`${props.newTabLabel} in ${project().name}`}
                title={`${props.newTabLabel} (${keysOf("newTab")})`}
                onClick={() => {
                  props.onNewTab(project().id);
                }}
              >
                <PlusIcon />
              </button>
              <button
                type="button"
                class="icon-button add-options"
                data-new-tab={project().id}
                aria-label={`New tab options in ${project().name}`}
                aria-haspopup="dialog"
                title={`New tab options (${keysOf("pickTab")})`}
                onClick={(event) => {
                  props.onPickTab(
                    project().id,
                    event.currentTarget.getBoundingClientRect(),
                  );
                }}
              >
                <ChevronIcon />
              </button>
              <button
                type="button"
                class="icon-button remove"
                aria-label={`Remove ${project().name}`}
                title="Remove project (the folder stays)"
                onClick={() => {
                  const { id } = project();
                  if (props.tabCount === 0) props.onRemove(id);
                  else {
                    props.onRemove(id, () => {
                      // Another project may have taken this place during the look.
                      if (shown === id) setConfirming(true);
                    });
                  }
                }}
              >
                <CloseIcon />
              </button>
            </>
          )}
        </Show>
      </div>
      <Show when={confirming() && props.group.project}>
        {(project) => (
          <div class="confirm" role="alert">
            <p>
              Close {tabs()} and remove {project().name}? The folder stays.
            </p>
            <div class="confirm-actions">
              <button
                type="button"
                class="danger"
                onClick={() => {
                  const id = project().id;
                  setConfirming(false);
                  props.onRemove(id);
                }}
              >
                Remove
              </button>
              <button type="button" onClick={() => setConfirming(false)}>
                Cancel
              </button>
            </div>
          </div>
        )}
      </Show>
    </>
  );
}

function RenameField(props: {
  title: string;
  label: string;
  onDone: (title: string | undefined) => void;
}) {
  let done = false;
  const finish = (title: string | undefined) => {
    if (done) return;
    done = true;
    props.onDone(title);
  };

  return (
    <input
      class="rename"
      value={props.title}
      aria-label={props.label}
      ref={(el) => {
        queueMicrotask(() => {
          el.focus();
          el.select();
        });
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") finish(event.currentTarget.value);
        if (event.key === "Escape") finish(undefined);
      }}
      onBlur={(event) => {
        finish(event.currentTarget.value);
      }}
    />
  );
}
