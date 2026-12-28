import { isOtherCli, runsChat, type Tab, type TabAccount } from "./tab";

export type ProjectId = number;
export type TabId = number;

export interface Project {
  id: ProjectId;
  name: string;
  folder: string;
  /** Start a task's settings for this project; absent until first used. */
  tasks?: ProjectTasks;
}

export interface ProjectTasks {
  /** The folder of task files, chosen once per project. */
  folder: string | null;
  /** The project's own task prompt; `null` uses the default. */
  prompt: string | null;
  /** The account the last task in this project opened on. */
  account: number | null;
  /** The program the last task in this project opened on; absent means Claude Code. */
  program?: string | null;
  /** Worktrees whose PR merged are removed at start and hourly; absent means off. */
  cleanMerged?: boolean;
}

export interface TreeTab {
  id: TabId;
  /** `null` for a setup tab, such as signing an account in, that belongs to no project. */
  projectId: ProjectId | null;
  parentId: TabId | null;
  title: string;
  /** The chat's own title, shown while the tab has its default one; never saved, since it is chat text. */
  chatTitle?: string;
  launch: Tab;
  /** A coder tab's task and handoff file, set by Start a task or a first Send handoff. */
  handoff?: TabHandoff;
}

export type HandoffState = "working" | "ready" | "sent";

export interface TabHandoff {
  /** `TASK-026`. */
  taskId: string;
  file: string;
  /** Milliseconds since the epoch when the task opened; an older file is an earlier run's. */
  since: number;
  state: HandoffState;
}

export interface Tree {
  projects: Project[];
  tabs: TreeTab[];
  nextId: number;
}

export interface Row {
  tab: TreeTab;
  sub: boolean;
  /** The last sub-tab under its planner, where the tree line stops. */
  last: boolean;
}

export interface Group {
  project: Project | null;
  rows: Row[];
}

export function emptyTree(): Tree {
  return { projects: [], tabs: [], nextId: 1 };
}

export function folderName(folder: string): string {
  const parts = folder.split(/[\\/]+/).filter((part) => part !== "");
  return parts.at(-1) ?? folder;
}

/** Adding a folder that is already a project returns that project. */
export function addProject(tree: Tree, folder: string): [Tree, ProjectId] {
  const known = tree.projects.find(
    (p) => p.folder.toLowerCase() === folder.toLowerCase(),
  );
  if (known) return [tree, known.id];
  const project = { id: tree.nextId, name: folderName(folder), folder };
  return [
    { ...tree, projects: [...tree.projects, project], nextId: tree.nextId + 1 },
    project.id,
  ];
}

export function renameProject(tree: Tree, id: ProjectId, name: string): Tree {
  const trimmed = name.trim();
  if (trimmed === "") return tree;
  return {
    ...tree,
    projects: tree.projects.map((p) =>
      p.id === id ? { ...p, name: trimmed } : p,
    ),
  };
}

/** The projects in the sidebar's order, but `id` first. */
export function shownFirst(
  projects: readonly Project[],
  id: ProjectId | undefined,
): Project[] {
  return [
    ...projects.filter((p) => p.id === id),
    ...projects.filter((p) => p.id !== id),
  ];
}

/** Forgets the project and its tabs; its folder is left alone. */
export function removeProject(tree: Tree, id: ProjectId): Tree {
  return {
    ...tree,
    projects: tree.projects.filter((p) => p.id !== id),
    tabs: tree.tabs.filter((t) => t.projectId !== id),
  };
}

export function defaultTitle(tab: Tab): string {
  return tab.account ? `${tab.label} · ${tab.account.name}` : tab.label;
}

/** The name a tab shows: the user's, else its chat's, else the default. */
export function shownTitle(tab: TreeTab): string {
  return tab.title === defaultTitle(tab.launch)
    ? (tab.chatTitle ?? tab.title)
    : tab.title;
}

export function setChatTitle(
  tree: Tree,
  id: TabId,
  chatTitle: string | undefined,
): Tree {
  if (tree.tabs.find((t) => t.id === id)?.chatTitle === chatTitle) return tree;
  return {
    ...tree,
    tabs: tree.tabs.map((t) => (t.id === id ? { ...t, chatTitle } : t)),
  };
}

/** A tab that can hold sub-tabs: a Claude Code or Antigravity tab at the top of a project. */
export function isPlanner(tab: TreeTab): boolean {
  return (
    tab.projectId !== null &&
    tab.parentId === null &&
    runsChat(tab.launch.program)
  );
}

export function planners(tree: Tree, projectId: ProjectId): TreeTab[] {
  return tree.tabs.filter((t) => t.projectId === projectId && isPlanner(t));
}

export function canParent(
  tree: Tree,
  projectId: ProjectId | null,
  parentId: TabId | null,
): boolean {
  if (parentId === null) return true;
  const parent = tree.tabs.find((t) => t.id === parentId);
  return (
    parent !== undefined && isPlanner(parent) && parent.projectId === projectId
  );
}

export function addTab(
  tree: Tree,
  place: { projectId: ProjectId | null; parentId: TabId | null },
  launch: Tab,
): [Tree, TabId] {
  const tab: TreeTab = {
    id: tree.nextId,
    projectId: place.projectId,
    parentId: canParent(tree, place.projectId, place.parentId)
      ? place.parentId
      : null,
    title: defaultTitle(launch),
    launch,
  };
  return [
    { ...tree, tabs: [...tree.tabs, tab], nextId: tree.nextId + 1 },
    tab.id,
  ];
}

/** The tab under another account; a title never renamed follows the account's name. */
export function moveToAccount(
  tree: Tree,
  id: TabId,
  account: TabAccount,
): Tree {
  return {
    ...tree,
    tabs: tree.tabs.map((t) => {
      if (t.id !== id) return t;
      const moved = { id: account.id, name: account.name };
      const launch: Tab = {
        ...t.launch,
        // An Antigravity chat has no account; only the shell after it moves.
        ...(isOtherCli(t.launch.program)
          ? { shellAccount: moved }
          : { account: moved }),
        spec: { ...t.launch.spec, account: account.id },
      };
      const title =
        t.title === defaultTitle(t.launch) ? defaultTitle(launch) : t.title;
      return { ...t, title, launch };
    }),
  };
}

/** The tree with each tab's account named as in `accounts`; a title never renamed follows, as in `moveToAccount`. */
export function withAccountNames(
  tree: Tree,
  accounts: readonly TabAccount[],
): Tree {
  const nameOf = (account: TabAccount | null | undefined) => {
    const name = accounts.find((a) => a.id === account?.id)?.name;
    return account && name !== undefined && name !== account.name
      ? { id: account.id, name }
      : account;
  };
  let next = tree;
  for (const tab of tree.tabs) {
    const account = nameOf(tab.launch.account) ?? null;
    const shell = nameOf(tab.launch.shellAccount);
    if (account === tab.launch.account && shell === tab.launch.shellAccount)
      continue;
    const launch: Tab = {
      ...tab.launch,
      account,
      ...(shell === undefined ? {} : { shellAccount: shell }),
    };
    const title =
      tab.title === defaultTitle(tab.launch) ? defaultTitle(launch) : tab.title;
    next = {
      ...next,
      tabs: next.tabs.map((t) => (t === tab ? { ...t, title, launch } : t)),
    };
  }
  return next;
}

export function setHandoff(tree: Tree, id: TabId, handoff: TabHandoff): Tree {
  return {
    ...tree,
    tabs: tree.tabs.map((t) => (t.id === id ? { ...t, handoff } : t)),
  };
}

export function renameTab(tree: Tree, id: TabId, title: string): Tree {
  const trimmed = title.trim();
  if (trimmed === "") return tree;
  return {
    ...tree,
    tabs: tree.tabs.map((t) => (t.id === id ? { ...t, title: trimmed } : t)),
  };
}

/** The tab's main and extra folders; the caller restarts the tab when the main one changed. */
export function setFolders(
  tree: Tree,
  id: TabId,
  cwd: string | null,
  dirs: readonly string[],
): Tree {
  return {
    ...tree,
    tabs: tree.tabs.map((t) =>
      t.id === id
        ? {
            ...t,
            launch: {
              ...t.launch,
              spec: { ...t.launch.spec, cwd, dirs: [...dirs] },
            },
          }
        : t,
    ),
  };
}

/** A closed planner's sub-tabs stay open and move up to the top of its project. */
export function closeTab(tree: Tree, id: TabId): Tree {
  return {
    ...tree,
    tabs: tree.tabs
      .filter((t) => t.id !== id)
      .map((t) => (t.parentId === id ? { ...t, parentId: null } : t)),
  };
}

/** Moves a tab under another planner, or to the top with `null`; a tab with sub-tabs stays put. */
export function moveTab(tree: Tree, id: TabId, parentId: TabId | null): Tree {
  const tab = tree.tabs.find((t) => t.id === id);
  if (!tab || id === parentId) return tree;
  if (parentId !== null && tree.tabs.some((t) => t.parentId === id))
    return tree;
  if (!canParent(tree, tab.projectId, parentId)) return tree;
  return {
    ...tree,
    tabs: tree.tabs.map((t) => (t.id === id ? { ...t, parentId } : t)),
  };
}

function rowsOf(tabs: TreeTab[]): Row[] {
  const rows: Row[] = [];
  for (const top of tabs.filter((t) => t.parentId === null)) {
    const shown = tabs.filter((t) => t.parentId === top.id);
    rows.push({ tab: top, sub: false, last: false });
    shown.forEach((kid, i) => {
      rows.push({
        tab: kid,
        sub: true,
        last: i === shown.length - 1,
      });
    });
  }
  return rows;
}

/** Setup tabs first, then each project; a search keeps a planner whose sub-tabs match. */
export function groups(tree: Tree): Group[] {
  const setup = rowsOf(tree.tabs.filter((t) => t.projectId === null));
  const projects = tree.projects.map((project) => ({
    project,
    rows: rowsOf(tree.tabs.filter((t) => t.projectId === project.id)),
  }));
  return setup.length > 0
    ? [{ project: null, rows: setup }, ...projects]
    : projects;
}

/** Tab ids in the order the sidebar lists them. */
export function tabOrder(tree: Tree): TabId[] {
  return groups(tree).flatMap((g) => g.rows.map((r) => r.tab.id));
}

/** The tab to show after `id` closes: the next one in the list, else the one before. */
export function neighbour(tree: Tree, id: TabId): TabId | undefined {
  const order = tabOrder(tree);
  const at = order.indexOf(id);
  if (at === -1) return undefined;
  return order[at + 1] ?? order[at - 1];
}

export function stepTab(
  tree: Tree,
  id: TabId | undefined,
  step: 1 | -1,
): TabId | undefined {
  const order = tabOrder(tree);
  if (order.length === 0) return undefined;
  const at = id === undefined ? -1 : order.indexOf(id);
  if (at === -1) return step === 1 ? order[0] : order.at(-1);
  return order[(at + step + order.length) % order.length];
}

/** `next` with each row that did not change taken from `previous`, so a keyed list keeps its DOM. */
export function reuseRows(previous: readonly Group[], next: Group[]): Group[] {
  return next.map((group) => {
    const old = previous.find((g) => g.project === group.project);
    if (!old) return group;
    const rows = group.rows.map(
      (row) =>
        old.rows.find(
          (r) => r.tab === row.tab && r.sub === row.sub && r.last === row.last,
        ) ?? row,
    );
    const same =
      rows.length === old.rows.length &&
      rows.every((r, i) => r === old.rows[i]);
    return same ? old : { ...group, rows };
  });
}
