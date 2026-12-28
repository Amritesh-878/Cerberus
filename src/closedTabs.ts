import type { Profiles } from "./accounts";
import type { ProgramChoice } from "./pty";
import { repointed } from "./repoint";
import { fromSaved, type SavedTab, toSaved } from "./saved";
import {
  canParent,
  defaultTitle,
  type ProjectId,
  type TabId,
  type Tree,
} from "./tree";

/** A tab the user closed, as a restart would read it. */
export interface ClosedTab {
  tab: SavedTab;
  /** Whether the user named it; a default name follows its account's. */
  named: boolean;
  /** Its program's name, for when that is gone. */
  label: string;
  /** The project's tabs that came after it, nearest first. */
  after: TabId[];
}

/** One in the list, with its number in the order of closing. */
interface Listed extends ClosedTab {
  nth: number;
}

const MOST = 10;

/** The tab as it is before it closes; none for a setup tab. */
export function closedFrom(tree: Tree, id: TabId): ClosedTab | undefined {
  const at = tree.tabs.findIndex((t) => t.id === id);
  const tab = tree.tabs[at];
  const saved = toSaved(tree).tabs.find((t) => t.id === id);
  if (!tab || !saved) return undefined;
  return {
    tab: saved,
    named: tab.title !== defaultTitle(tab.launch),
    label: tab.launch.label,
    after: tree.tabs
      .slice(at + 1)
      .filter((t) => t.projectId === tab.projectId)
      .map((t) => t.id),
  };
}

/** The tree with the closed tab in its place again, under a new id. */
export function withClosed(
  tree: Tree,
  closed: ClosedTab,
  profiles: Profiles,
  programs: readonly ProgramChoice[],
): [Tree, TabId] | undefined {
  const { tab: old } = closed;
  if (!tree.projects.some((p) => p.id === old.projectId)) return undefined;
  const id = tree.nextId;
  const parentId = canParent(tree, old.projectId, old.parentId)
    ? old.parentId
    : null;
  const alone = fromSaved(
    { projects: [], tabs: [{ ...old, id, parentId }], nextId: id + 1 },
    profiles,
    programs,
  );
  // An account that came back on a removed one's folder takes its closed tabs too.
  const [tab] = repointed(alone, profiles).tabs;
  if (!tab) return undefined;
  const title = closed.named ? tab.title : defaultTitle(tab.launch);
  // One dragged to another project since says nothing about the place in this one.
  const next = closed.after.find((a) =>
    tree.tabs.some((t) => t.id === a && t.projectId === old.projectId),
  );
  const at =
    next === undefined
      ? tree.tabs.length
      : tree.tabs.findIndex((t) => t.id === next);
  const tabs = [...tree.tabs];
  tabs.splice(at, 0, { ...tab, title });
  return [{ ...tree, tabs, nextId: id + 1 }, id];
}

/** The tabs closed since Cerberus started, the last one first to come back; kept in memory only. */
export function createClosedTabs() {
  let list: Listed[] = [];
  let closes = 0;
  // Taken off the list, but not brought back yet, so the core must not forget them.
  const coming = new Set<TabId>();
  return {
    add: (closed: ClosedTab | undefined) => {
      closes += 1;
      if (closed) list = [...list, { ...closed, nth: closes }].slice(-MOST);
    },
    take: (): Listed | undefined => {
      const last = list.at(-1);
      list = list.slice(0, -1);
      if (last) coming.add(last.tab.id);
      return last;
    },
    /** It is back, or never will be. */
    done: (id: TabId) => {
      coming.delete(id);
    },
    /** It couldn't come back just now, so a later press tries it again; `made` is the tab opened for it, which the user may have closed too. */
    putBack: (closed: Listed, made?: TabId) => {
      const again = list.find((other) => other.tab.id === made);
      const back = again
        ? { ...again, tab: { ...again.tab, id: closed.tab.id } }
        : closed;
      list = [...list.filter((other) => other !== again), back]
        .sort((a, b) => a.nth - b.nth)
        .slice(-MOST);
    },
    /** The others find the tab they were under or before by its new id. */
    renamed: (old: TabId, id: TabId) => {
      const now = (t: TabId) => (t === old ? id : t);
      list = list.map((closed) => ({
        ...closed,
        tab: {
          ...closed.tab,
          parentId: closed.tab.parentId && now(closed.tab.parentId),
        },
        after: closed.after.map(now),
      }));
    },
    forgetProject: (id: ProjectId) => {
      list = list.filter((closed) => closed.tab.projectId !== id);
    },
    /** The ids whose chat and variables the core still holds. */
    ids: (): TabId[] => [...coming, ...list.map((closed) => closed.tab.id)],
  };
}
