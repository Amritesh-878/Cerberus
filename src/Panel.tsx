import {
  createEffect,
  createMemo,
  createSignal,
  For,
  Match,
  on,
  Show,
  Switch,
  untrack,
} from "solid-js";

import { AgyConnectorsCard, AgySkillsCard, AgyUsageCard } from "./AgyCards";
import {
  type AccountId,
  type PanelCard,
  type Profiles,
  savedColor,
} from "./accounts";
import { AccountTag } from "./AccountTag";
import { Card, PanelTabs, Row } from "./Cards";
import { ChecklistCard } from "./ChecklistCard";
import type { ChatCard, Checklists } from "./checklist";
import {
  BranchIcon,
  CloseIcon,
  CodeIcon,
  DiffIcon,
  FolderIcon,
  GearIcon,
  MoreIcon,
  PeopleIcon,
  PlugIcon,
  PlusIcon,
  SkillIcon,
  StarIcon,
  TypeIcon,
} from "./icons";
import { NotesCard } from "./NotesCard";
import {
  type Changes,
  connectorScope,
  noPullsText,
  openFolder,
  openPr,
  openVsCode,
  type PrRow,
  prLink,
  prReady,
  type Skill,
  skillCommand,
  skillSource,
} from "./panelData";
import {
  createPanelFeed,
  type FolderChanges,
  type Loaded,
  type RepoPrs,
  type Target,
} from "./panelFeed";
import type { PanelState } from "./panelPrefs";
import { PanelTabBar } from "./PanelTabs";
import { type PrActions, PrList } from "./PrList";
import { type RowAction, RowActions } from "./RowActions";
import { createShiftHeld } from "./shiftHeld";
import type { LiveView } from "./live";
import type { Place } from "./looking";
import { ContextCard } from "./LiveCards";
import { PanelEdge } from "./SidebarEdge";
import type { Statuses } from "./statuses";
import { isOtherCli, takesFolders } from "./tab";
import { folderName, type TabId, type TreeTab } from "./tree";
import { UsageCard } from "./UsageCard";
import { OutputsCard, TasksCard } from "./WorkCards";
import { type TabKind, type WorktreeActions, WorktreeList } from "./Worktrees";
import { Button, IconButton } from "./ui/Button";
import { Fold } from "./ui/Fold";
import { Note } from "./ui/Form";

const CHAT_CARDS: readonly ChatCard[] = ["checklist", "notes"];

/** The value once loaded, so a card can show a note while loading or on an error. */
function loadedValue<T>(loaded: Loaded<T>): T | undefined {
  return loaded !== undefined && "value" in loaded ? loaded.value : undefined;
}

function loadedError<T>(loaded: Loaded<T>): string | undefined {
  return loaded !== undefined && "error" in loaded ? loaded.error : undefined;
}

function branchText(changes: Changes | undefined): string | undefined {
  if (changes?.kind !== "repo") return undefined;
  return changes.branch ?? `detached at ${changes.commit ?? "HEAD"}`;
}

/** The shown tab's account, folder, changes, connectors and skills; mounted only while open. */
export function Panel(props: {
  tab: TreeTab | undefined;
  profiles: Profiles;
  statuses: Statuses;
  state: PanelState;
  /** Whether the shown tab is a running chat that a shift-clicked skill can be typed into. */
  canType: boolean;
  onCreatePr: (folder: string, repo: string) => void;
  /** Types into the shown chat, never with Enter. */
  onType: (text: string) => void;
  /** The bridge's latest report, which changes as chats link and unlink. */
  links: unknown;
  windowPlace: Place;
  live: LiveView;
  /** The file the file pane shows, if any. */
  openedFile?: string;
  onOpenFile: (tab: TabId, path: string) => void;
  onEditEnvironment: () => void;
  /** Set for a planner tab, or a tab under one, which can open a task's coder tab. */
  onStartTask?: () => void;
  /** What each tab's chat has on its list and in its notes. */
  lists: Checklists;
  /** Whether the shown tab's chat has them; `coming` while a closed tab's are on their way back. */
  listed: "no" | "coming" | "yes";
  /** A new shell or Claude tab in a folder, beside the shown tab. */
  onOpenTab: (folder: string, kind: TabKind) => void;
  /** Saves a folder to the shown tab, as Edit environment's Add folder does. */
  onAddFolder: (folder: string) => void;
  /** A tab's title, to name the tabs running in a worktree. */
  tabTitle: (id: TabId) => string | undefined;
  /** The shown tab's project's automatic worktree removal; `undefined` when it has no project. */
  cleanMerged?: () => boolean | undefined;
  onCleanMerged?: (on: boolean) => Promise<void>;
  /** Over the chat, since beside it the chat would be too narrow; it then has its own close button. */
  overlay?: boolean;
  onClose?: () => void;
}) {
  // A Codex CLI tab shows only its folder, branch and changes; an Antigravity one adds its own cards.
  const otherCli = () => isOtherCli(props.tab?.launch.program ?? "");
  const isAgy = () => props.tab?.launch.program === "agy";
  const target = (): Target | undefined => {
    const tab = props.tab;
    if (tab === undefined) return undefined;
    return {
      tab: tab.id,
      folder: tab.launch.spec.cwd,
      account: tab.launch.account?.id ?? null,
      dirs: tab.launch.spec.dirs ?? [],
      otherCli: otherCli(),
    };
  };
  /** Who else can use the tab's checklist: an agy too old for Cerberus's folder has no tools. */
  const listPartner = (tab: TabId) => {
    if (isClaude()) return "Claude";
    return isAgy() && !props.lists.byHand(tab) ? "Gemini" : undefined;
  };
  const isClaude = () => props.tab?.launch.program === "claude";
  const chatName = () => (isClaude() ? "Claude" : "Gemini");
  /** The cards that apply to the shown tab, wherever they are. */
  const cards = (): readonly PanelCard[] => [
    "environment",
    "changes",
    ...(otherCli() && !isAgy()
      ? []
      : (["usage", "skills", "connectors"] as const)),
    ...(props.listed === "no" ? [] : (["checklist", "notes"] as const)),
    ...(isClaude() || isAgy() ? (["outputs", "tasks"] as const) : []),
  ];
  // With one of the two empty there is nothing to switch, so every card shows.
  const split = createMemo(
    () => new Set(cards().map((card) => props.state.tabOf(card))).size === 2,
  );
  // Keyed by the tab, so a card is about one chat from its first moment to its last.
  const listsTab = createMemo(() =>
    props.listed === "yes" ? props.tab?.id : undefined,
  );
  const changedOnSession = () => {
    const tab = listsTab();
    if (tab === undefined) return undefined;
    const cards = CHAT_CARDS.filter(
      (card) =>
        props.state.tabOf(card) === "session" &&
        props.lists.changedByChat(tab, card),
    );
    if (cards.length === 0) return undefined;
    return `${chatName()} changed the ${cards.join(" and the ")}`;
  };
  const inPanel = {
    shown: split,
    has: (card: PanelCard) =>
      card === "context" ||
      !split() ||
      props.state.tabOf(card) === props.state.tab(),
  };
  createEffect(() => {
    const tab = listsTab();
    if (tab === undefined) return;
    for (const card of CHAT_CARDS)
      if (inPanel.has(card) && props.lists.changedByChat(tab, card))
        props.lists.seen(tab, card);
  });
  const feed = createPanelFeed(
    target,
    () => props.links,
    untrack(() => props.windowPlace),
  );
  const [failed, setFailed] = createSignal<string>();
  const act = (doing: Promise<void>) => {
    doing.then(
      () => {
        setFailed(undefined);
      },
      (error: unknown) => setFailed(`Could not open it: ${String(error)}`),
    );
  };
  const folders = () => loadedValue(feed.folders()) ?? [];
  const changesOf = (folder: string) =>
    folders().find((f) => f.folder === folder)?.changes;
  const changes = () => folders()[0]?.changes;
  const prActions: PrActions = {
    open: (source, pr) => {
      act(openPr(source, pr.number));
    },
    copy: (source, pr) => {
      act(
        prLink(source, pr.number).then((link) =>
          navigator.clipboard.writeText(link),
        ),
      );
    },
    dismiss: (pr) => {
      props.state.dismiss(pr.key, pr.updated);
    },
    ready: (source, pr) => {
      prReady(source, pr.number).then(
        () => {
          setFailed(undefined);
          feed.rereadPrs();
        },
        (error: unknown) => setFailed(String(error)),
      );
    },
  };
  const inProject = () => props.tab?.projectId != null;
  // Passed as a call, not a ternary: Solid wraps a conditional prop in a memo, and one read from a click handler has no owner.
  const addFolder = () =>
    inProject() && takesFolders(props.tab?.launch.program ?? "")
      ? props.onAddFolder
      : undefined;
  const worktreeActions: WorktreeActions = {
    openVsCode: (path) => {
      act(openVsCode(path));
    },
    openFolder: (path) => {
      act(openFolder(path));
    },
    get openTab() {
      return inProject() ? props.onOpenTab : undefined;
    },
    get cleanMerged() {
      return props.cleanMerged?.();
    },
    setCleanMerged: (on) => props.onCleanMerged?.(on) ?? Promise.resolve(),
  };
  const account = () => props.tab?.launch.account ?? null;
  const accountName = (id: number, fallback: string) =>
    props.profiles.accounts.find((a) => a.id === id)?.name ?? fallback;
  const connectors = () => loadedValue(feed.connectors());
  const skills = () => loadedValue(feed.skills());
  const isStarred = (skill: Skill) => {
    const id = account()?.id;
    return id !== undefined && props.state.favourites(id).includes(skill.name);
  };
  const starred = () => (skills() ?? []).filter(isStarred);
  const unstarred = () => (skills() ?? []).filter((s) => !isStarred(s));
  let aside: HTMLElement | undefined;
  // The star last toggled while it had the focus; its row is redrawn in the other group, and again if the save fails.
  let toggled: { account: AccountId; name: string } | undefined;
  createEffect(
    on(
      createMemo(() => JSON.stringify(starred().map((s) => s.name))),
      () => {
        // Only a focus the redraw dropped comes back, never one the user moved.
        if (document.activeElement !== document.body) return;
        if (toggled === undefined || toggled.account !== account()?.id) return;
        const card = aside?.querySelector('[data-card="skills"]');
        const label = favouriteLabel(toggled.name);
        const star = [
          ...(card?.querySelectorAll<HTMLElement>(".star") ?? []),
        ].find((s) => s.getAttribute("aria-label") === label);
        const next =
          star ??
          card?.querySelector<HTMLElement>(".skills-more") ??
          card?.querySelector<HTMLElement>(".card-title");
        next?.focus();
      },
      { defer: true },
    ),
  );
  const shiftHeld = createShiftHeld();
  const skillRow = (skill: Skill) => (
    <SkillRow
      skill={skill}
      starred={isStarred(skill)}
      account={account()?.id}
      state={props.state}
      canType={props.canType}
      shiftHeld={shiftHeld()}
      onToggled={(name, focused) => {
        const id = account()?.id;
        toggled =
          focused && id !== undefined ? { account: id, name } : undefined;
      }}
      onType={props.onType}
    />
  );

  return (
    <PanelTabs.Provider value={inPanel}>
      <aside
        class="panel"
        ref={(el) => {
          aside = el;
        }}
        aria-label="Tab details"
        style={{ "--panel-width": `${String(props.state.width())}px` }}
      >
        <PanelEdge
          width={props.state.width()}
          onWidth={(width) => {
            props.state.drag(width);
          }}
          onDone={() => {
            props.state.save();
          }}
        />
        <Show when={props.overlay}>
          <div class="panel-over-bar">
            <span>Tab details</span>
            <IconButton
              label="Close the panel"
              title="Close the panel"
              onClick={() => {
                props.onClose?.();
              }}
            >
              <CloseIcon />
            </IconButton>
          </div>
        </Show>
        <div class="panel-cards">
          <Show when={split() || isClaude() || isAgy()}>
            <div class="panel-top">
              <Show when={split()}>
                <PanelTabBar state={props.state} changed={changedOnSession()} />
              </Show>
              <Show when={isClaude() || isAgy()}>
                <ContextCard
                  live={props.live.tabs.find((t) => t.tab === props.tab?.id)}
                  liveOn={props.profiles.live}
                  canType={props.canType}
                  state={props.state}
                  onCompact={() => {
                    props.onType("/compact");
                  }}
                />
              </Show>
            </div>
          </Show>
          <Show
            when={props.tab}
            fallback={<p class="panel-empty">Open a tab to see its details.</p>}
          >
            <Card
              id="environment"
              title="Environment"
              state={props.state}
              action={
                <Show when={props.tab?.projectId != null}>
                  <IconButton
                    size="small"
                    class="card-action"
                    label="Edit environment"
                    title="Edit environment: name, folders and variables"
                    onClick={() => {
                      props.onEditEnvironment();
                    }}
                  >
                    <GearIcon />
                  </IconButton>
                </Show>
              }
            >
              <Show
                when={account()}
                fallback={
                  <Show when={!otherCli()}>
                    <Row icon={<PeopleIcon />} text="No account" />
                  </Show>
                }
              >
                {(tabAccount) => {
                  const status = () => props.statuses.get(tabAccount().id);
                  return (
                    <Row
                      icon={
                        <Show
                          when={props.profiles.accounts.length > 1}
                          fallback={<PeopleIcon />}
                        >
                          <AccountTag
                            id={tabAccount().id}
                            color={savedColor(props.profiles, tabAccount().id)}
                          />
                        </Show>
                      }
                      text={accountName(tabAccount().id, tabAccount().name)}
                      detail={
                        status()?.state === "loggedIn"
                          ? (status()?.email ?? null)
                          : (status()?.summary ?? "checking…")
                      }
                      meta={status()?.plan ?? undefined}
                    />
                  );
                }}
              </Show>
              <Show
                when={props.tab?.launch.spec.cwd}
                fallback={<Row icon={<FolderIcon />} text="Home folder" />}
              >
                {(folder) => (
                  <Row
                    icon={<FolderIcon />}
                    text={folderName(folder())}
                    title={`${folder()}\nOpen in the file manager`}
                    onClick={() => {
                      act(openFolder(folder()));
                    }}
                  />
                )}
              </Show>
              <For each={props.tab?.launch.spec.dirs ?? []}>
                {(dir) => (
                  <Row
                    icon={<FolderIcon />}
                    text={folderName(dir)}
                    detail={branchText(changesOf(dir))}
                    title={`${dir}\nOpen in the file manager`}
                    onClick={() => {
                      act(openFolder(dir));
                    }}
                  />
                )}
              </For>
              <Show when={branchText(changes())}>
                {(branch) => <Row icon={<BranchIcon />} text={branch()} />}
              </Show>
              <Show when={props.onStartTask !== undefined}>
                <Row
                  icon={<PlusIcon />}
                  text={"Start a task…"}
                  title="Opens a coder tab with the task's prompt typed in"
                  onClick={() => {
                    props.onStartTask?.();
                  }}
                />
              </Show>
            </Card>
            <Show when={props.listed === "coming"}>
              <Card id="checklist" title="Checklist" state={props.state}>
                <Note>Bringing the tab back…</Note>
              </Card>
              <Card id="notes" title="Notes" state={props.state}>
                <Note>Bringing the tab back…</Note>
              </Card>
            </Show>
            <Show when={listsTab()} keyed>
              {(tab) => (
                <>
                  <ChecklistCard
                    tab={tab}
                    lists={props.lists}
                    state={props.state}
                    shared={listPartner(tab)}
                  />
                  <NotesCard
                    tab={tab}
                    lists={props.lists}
                    state={props.state}
                    program={chatName()}
                    canType={props.canType}
                    onType={props.onType}
                  />
                </>
              )}
            </Show>
            <Show when={isClaude() || isAgy()}>
              <OutputsCard
                runsAgy={isAgy() && props.canType}
                live={props.live.tabs.find((t) => t.tab === props.tab?.id)}
                liveOn={props.profiles.live}
                state={props.state}
                opened={props.openedFile}
                onOpenFile={props.onOpenFile}
              />
              <TasksCard
                runsAgy={isAgy() && props.canType}
                tab={props.tab?.id}
                canType={props.canType}
                onType={props.onType}
                live={props.live.tabs.find((t) => t.tab === props.tab?.id)}
                liveOn={props.profiles.live}
                state={props.state}
              />
            </Show>
            <Show when={isAgy()}>
              <AgyUsageCard
                pool={props.live.agy}
                liveOn={props.profiles.live}
                warnAt={props.profiles.warnAt}
                state={props.state}
              />
              <AgySkillsCard
                folder={props.tab?.launch.spec.cwd ?? null}
                focused={props.windowPlace.focused()}
                state={props.state}
              />
              <AgyConnectorsCard
                folder={props.tab?.launch.spec.cwd ?? null}
                focused={props.windowPlace.focused()}
                state={props.state}
              />
            </Show>
            <Show when={!otherCli()}>
              <UsageCard
                profiles={props.profiles}
                pool={props.live.pool}
                state={props.state}
              />
            </Show>
            <Card id="changes" title="Changes" state={props.state}>
              <ChangesBody
                tab={props.tab?.id ?? 0}
                tabTitle={props.tabTitle}
                worktreeActions={worktreeActions}
                onAddFolder={addFolder()}
                folder={props.tab?.launch.spec.cwd ?? null}
                folders={feed.folders()}
                prs={loadedValue(feed.prs()) ?? []}
                isDismissed={(pr) =>
                  props.state.isDismissed(pr.key, pr.updated)
                }
                actions={prActions}
                onCreatePr={props.onCreatePr}
                onOpenVsCode={(folder) => {
                  act(openVsCode(folder));
                }}
              />
            </Card>
            <Show when={!otherCli()}>
              <Card
                id="skills"
                title="Skills"
                meta={skills()?.length ? String(skills()?.length) : undefined}
                keepsRows={starred().length > 0}
                state={props.state}
              >
                <Show
                  when={skills()}
                  fallback={
                    <Note>{loadedError(feed.skills()) ?? "Reading…"}</Note>
                  }
                >
                  <For each={starred()}>{skillRow}</For>
                  <Show when={starred().length > 0 && unstarred().length > 0}>
                    <Fold
                      class="skills-more"
                      open={!props.state.collapsed("skills")}
                      onToggle={() => {
                        props.state.toggleCard("skills");
                      }}
                    >
                      {unstarred().length} more
                    </Fold>
                  </Show>
                  <Show when={!props.state.collapsed("skills")}>
                    <For each={unstarred()}>{skillRow}</For>
                  </Show>
                  <Show when={skills()?.length === 0}>
                    <Note>No skills</Note>
                  </Show>
                </Show>
              </Card>
              <Card
                id="connectors"
                title="Connectors"
                subtitle="MCP servers this chat loads"
                meta={
                  connectors()?.servers.length
                    ? `${String(connectors()?.servers.length)} configured`
                    : undefined
                }
                state={props.state}
              >
                <Show
                  when={connectors()}
                  fallback={
                    <Note>{loadedError(feed.connectors()) ?? "Reading…"}</Note>
                  }
                >
                  {(found) => (
                    <>
                      <For
                        each={found().servers}
                        fallback={<Note>None configured</Note>}
                      >
                        {(server) => (
                          <Row
                            icon={<PlugIcon />}
                            text={server.name}
                            meta={`${server.kind} · ${connectorScope(server.scope)}`}
                          />
                        )}
                      </For>
                      <For each={found().unreadable}>
                        {(file) => <Note>Could not read {file}</Note>}
                      </For>
                      <Note faint>Connectors from claude.ai aren't listed</Note>
                    </>
                  )}
                </Show>
              </Card>
            </Show>
            <Show when={failed()}>
              {(message) => <p class="panel-error">{message()}</p>}
            </Show>
            <Show when={props.state.reordered()}>
              <Button
                kind="quiet"
                size="small"
                class="panel-reset"
                onClick={() => {
                  props.state.resetOrder();
                }}
              >
                Reset card order
              </Button>
            </Show>
          </Show>
        </div>
      </aside>
    </PanelTabs.Provider>
  );
}

function skillTitle(skill: Skill, canType: boolean): string {
  const command = skillCommand(skill.name);
  const lines = [
    skill.description,
    skill.uses > 0
      ? `Used ${String(skill.uses)} time${skill.uses === 1 ? "" : "s"}`
      : null,
    canType
      ? `Shift-click or Shift+Enter types ${command} for you to send`
      : `Shift-click types ${command} in Claude Code tabs`,
  ];
  return lines.filter((line) => line !== null).join("\n");
}

function favouriteLabel(name: string): string {
  return `Favourite ${name}`;
}

function SkillRow(props: {
  skill: Skill;
  starred: boolean;
  account: AccountId | undefined;
  state: PanelState;
  canType: boolean;
  shiftHeld: boolean;
  /** Before a star changes; whether the star had the focus. */
  onToggled: (name: string, focused: boolean) => void;
  onType: (text: string) => void;
}) {
  const [pointed, setPointed] = createSignal(false);
  const [focused, setFocused] = createSignal(false);
  const wouldType = () =>
    props.canType && props.shiftHeld && (pointed() || focused());
  const insert = () => {
    if (props.canType) props.onType(skillCommand(props.skill.name));
  };
  return (
    <div
      class="card-row skill-row"
      title={skillTitle(props.skill, props.canType)}
    >
      <button
        type="button"
        class="skill-main"
        classList={{ types: wouldType() }}
        onPointerEnter={() => setPointed(true)}
        onPointerLeave={() => setPointed(false)}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        // Keeps a shift-click from selecting text across the rows.
        onMouseDown={(event) => {
          if (event.shiftKey) event.preventDefault();
        }}
        // A plain click does nothing, so only Shift with a click or Enter types.
        onClick={(event) => {
          if (event.shiftKey) insert();
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" && event.shiftKey) {
            event.preventDefault();
            insert();
          }
        }}
      >
        <span class="row-icon">
          <Show when={wouldType()} fallback={<SkillIcon />}>
            <TypeIcon />
          </Show>
        </span>
        <span class="row-text">
          <span class="row-main">{props.skill.name}</span>
          <Show
            when={
              skillSource(props.skill.scope) !== null ||
              props.skill.description !== null
            }
          >
            <span class="row-detail">
              <Show when={skillSource(props.skill.scope)}>
                {(source) => <span class="row-tag">{source()}</span>}
              </Show>
              {props.skill.description}
            </span>
          </Show>
        </span>
      </button>
      {/* An id, which may be 0, so the check is against undefined rather than truthiness. */}
      <Show when={props.account !== undefined}>
        <IconButton
          size="small"
          class="star"
          label={favouriteLabel(props.skill.name)}
          aria-pressed={props.starred}
          title={props.starred ? "Unpin from the top" : "Pin to the top"}
          onClick={(event) => {
            if (props.account === undefined) return;
            props.onToggled(
              props.skill.name,
              document.activeElement === event.currentTarget,
            );
            props.state.toggleFavourite(props.account, props.skill.name);
          }}
        >
          <StarIcon />
        </IconButton>
      </Show>
    </div>
  );
}

type RepoChanges = Extract<Changes, { kind: "repo" }>;

function RepoRow(props: {
  folder: string;
  repo: RepoChanges;
  /** Shown because the chat wrote into it, not because it is one of the tab's folders. */
  written: boolean;
  worktreesShown: boolean;
  onWorktrees: () => void;
  onAddToTab: (() => void) | undefined;
  onCreatePr: (folder: string, repo: string) => void;
  onOpenVsCode: (folder: string) => void;
}) {
  const [menu, setMenu] = createSignal(false);
  const items = (): RowAction[] => {
    const all: RowAction[] = [
      {
        label: props.worktreesShown ? "Hide worktrees" : "Worktrees",
        pick: props.onWorktrees,
      },
    ];
    const add = props.onAddToTab;
    if (props.written && add) {
      all.push({
        label: "Add to the tab",
        title: "Adds it to this tab's folders",
        pick: add,
      });
    }
    return all;
  };
  return (
    <div
      class="card-row repo-row"
      classList={{ written: props.written }}
      title={
        props.repo.base === null
          ? `${props.repo.name}\nUncommitted work`
          : `${props.repo.name}\nAgainst ${props.repo.base}, uncommitted work included`
      }
    >
      <span class="row-icon">
        <DiffIcon />
      </span>
      <span class="row-text">
        <span class="row-main">{props.repo.name}</span>
        <Show when={props.written}>
          <span class="row-detail">{branchText(props.repo)}</span>
          <span class="row-detail row-tag">written by this chat</span>
        </Show>
      </span>
      <span class="row-meta">
        <span class="added">+{props.repo.added}</span>
        <span class="removed">−{props.repo.removed}</span>
      </span>
      <span class="row-meta">
        {/* No GitHub repo to name means no PR to create; the card says why below. */}
        <Show
          when={props.repo.pulls.kind === "github" ? props.repo.pulls : null}
        >
          {(pulls) => (
            <Button
              size="small"
              disabled={!props.repo.gh || props.repo.branch === null}
              title={
                props.repo.gh
                  ? `Opens a shell with gh pr create typed for you to run, for ${pulls().repo}`
                  : "Install the GitHub CLI (gh) to create a PR from here"
              }
              onClick={() => {
                props.onCreatePr(props.folder, pulls().repo);
              }}
            >
              Create PR
            </Button>
          )}
        </Show>
        <Show when={props.repo.vscode}>
          <IconButton
            boxed
            label="Open in VS Code"
            title="Open in VS Code to see the diff"
            onClick={() => {
              props.onOpenVsCode(props.folder);
            }}
          >
            <CodeIcon />
          </IconButton>
        </Show>
        <IconButton
          boxed
          label={`More for ${props.repo.name}`}
          aria-haspopup="menu"
          aria-expanded={menu()}
          onClick={() => setMenu((open) => !open)}
        >
          <MoreIcon />
        </IconButton>
      </span>
      <Show when={menu()}>
        <RowActions items={items()} onClose={() => setMenu(false)} />
      </Show>
    </div>
  );
}

/** One row per repo among the tab's folders, the main folder first, each with its PRs below it. */
function ChangesBody(props: {
  tab: TabId;
  tabTitle: (id: TabId) => string | undefined;
  worktreeActions: WorktreeActions;
  onAddFolder: ((folder: string) => void) | undefined;
  folder: string | null;
  folders: Loaded<FolderChanges[]>;
  prs: RepoPrs[];
  isDismissed: (pr: PrRow) => boolean;
  actions: PrActions;
  onCreatePr: (folder: string, repo: string) => void;
  onOpenVsCode: (folder: string) => void;
}) {
  const main = () => loadedValue(props.folders)?.[0];
  // Folders in one repo show its row once, under the first of them.
  const repos = () => {
    const seen = new Map<
      string,
      { folder: string; repo: RepoChanges; written: boolean }
    >();
    for (const f of loadedValue(props.folders) ?? []) {
      const changes = f.changes;
      if (changes?.kind === "repo" && !seen.has(changes.root)) {
        seen.set(changes.root, {
          folder: f.folder,
          repo: changes,
          written: f.written === true,
        });
      }
    }
    return seen;
  };
  // Repos whose worktrees are shown, by root; a tab change closes them, so a list is always the shown tab's.
  const [shown, setShown] = createSignal<ReadonlySet<string>>(new Set());
  // A memo, so a save that changes the tab but not which tab it is keeps them open.
  const tabId = createMemo(() => props.tab);
  createEffect(on(tabId, () => setShown(new Set<string>()), { defer: true }));
  const toggle = (root: string) => {
    setShown((all) => {
      const next = new Set(all);
      if (!next.delete(root)) next.add(root);
      return next;
    });
  };
  // Keyed by root, so each poll's fresh objects keep the rows, and an open PR menu, in place.
  const roots = () => [...repos().keys()];
  // Worktrees of one GitHub repo list the same PRs; each shows once, under the first of them.
  const listedAbove = (root: string, key: string) => {
    const earlier = roots().slice(0, roots().indexOf(root));
    return props.prs.some(
      (r) => earlier.includes(r.root) && r.prs.some((pr) => pr.key === key),
    );
  };
  return (
    <Switch fallback={<Note>Reading…</Note>}>
      <Match when={props.folder === null}>
        <Note>No project folder</Note>
      </Match>
      <Match when={loadedError(props.folders)}>
        {(error) => <Note>{error()}</Note>}
      </Match>
      <Match when={loadedValue(props.folders)}>
        {/* Each folder's failure stays beside it, so the other repos still show. */}
        <For each={(loadedValue(props.folders) ?? []).filter((f) => f.error)}>
          {(failed) => (
            <Note>
              {folderName(failed.folder)}: {failed.error}
            </Note>
          )}
        </For>
        <Show when={main()?.changes?.kind === "notRepo"}>
          <Note>Not a git repository</Note>
        </Show>
        <Show when={main()?.changes?.kind === "noGit"}>
          <Note>Git is not installed</Note>
        </Show>
        <For each={roots()}>
          {(root) => (
            <>
              <Show when={repos().get(root)}>
                {(found) => (
                  <>
                    <RepoRow
                      folder={found().folder}
                      repo={found().repo}
                      written={found().written}
                      worktreesShown={shown().has(root)}
                      onWorktrees={() => {
                        toggle(root);
                      }}
                      onAddToTab={
                        props.onAddFolder
                          ? () => props.onAddFolder?.(found().folder)
                          : undefined
                      }
                      onCreatePr={props.onCreatePr}
                      onOpenVsCode={props.onOpenVsCode}
                    />
                    <Show when={noPullsText(found().repo.pulls)}>
                      {(text) => <Note>{text()}</Note>}
                    </Show>
                    <Show when={shown().has(root)}>
                      <WorktreeList
                        tab={props.tab}
                        folder={found().folder}
                        vscode={found().repo.vscode}
                        tabTitle={props.tabTitle}
                        actions={props.worktreeActions}
                      />
                    </Show>
                  </>
                )}
              </Show>
              <Show when={props.prs.find((r) => r.root === root)}>
                {(repoPrs) => (
                  <PrList
                    repo={repoPrs()}
                    isDismissed={(pr) =>
                      props.isDismissed(pr) || listedAbove(root, pr.key)
                    }
                    actions={props.actions}
                  />
                )}
              </Show>
            </>
          )}
        </For>
      </Match>
    </Switch>
  );
}
