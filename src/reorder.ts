import {
  isPlanner,
  type Project,
  type ProjectId,
  type TabId,
  type Tree,
  tabOrder,
  type TreeTab,
} from "./tree";

/** Where a dragged tab lands: beside a tab, under a planner as its last sub-tab, or at the end of a project. */
export type TabSpot =
  | { kind: "before" | "after" | "into"; tab: TabId }
  | { kind: "end"; project: ProjectId };

function sameOrder(a: readonly unknown[], b: readonly unknown[]): boolean {
  return a.length === b.length && a.every((item, i) => item === b[i]);
}

/** The tree with the tab at `spot`, its sub-tabs following it to another project; `tree` itself when the move is not allowed or changes nothing. */
export function placeTab(tree: Tree, id: TabId, spot: TabSpot): Tree {
  const tab = tree.tabs.find((t) => t.id === id);
  if (!tab || tab.projectId === null) return tree;
  const target =
    spot.kind === "end"
      ? undefined
      : tree.tabs.find((t) => t.id === spot.tab && t.id !== id);
  const projectId = spot.kind === "end" ? spot.project : target?.projectId;
  if (
    projectId === undefined ||
    projectId === null ||
    !tree.projects.some((p) => p.id === projectId)
  )
    return tree;
  let parentId: TabId | null = null;
  if (spot.kind === "into") {
    if (!target || !isPlanner(target)) return tree;
    parentId = target.id;
  } else if (target) {
    parentId = target.parentId;
  }
  const hasSubTabs = tree.tabs.some((t) => t.parentId === id);
  // Only a top-level tab can hold sub-tabs, and a tab never goes under itself.
  if (parentId !== null && (hasSubTabs || parentId === id)) return tree;

  const moved: TreeTab =
    tab.projectId === projectId && tab.parentId === parentId
      ? tab
      : { ...tab, projectId, parentId };
  const rest = tree.tabs
    .filter((t) => t.id !== id)
    .map((t) =>
      t.parentId === id && t.projectId !== projectId ? { ...t, projectId } : t,
    );
  // A sub-tab's order is its order among its planner's, so the end of the list is the end of either.
  let at = rest.length;
  if (target && spot.kind !== "into") {
    at = rest.indexOf(target) + (spot.kind === "after" ? 1 : 0);
  }
  const next = {
    ...tree,
    tabs: [...rest.slice(0, at), moved, ...rest.slice(at)],
  };
  // Sub-tabs and top-level tabs interleave in the list, so only the order on screen says whether anything moved.
  return moved === tab && sameOrder(tabOrder(next), tabOrder(tree))
    ? tree
    : next;
}

/** The project moved in front of `before`, or to the end with `null`; `tree` itself when nothing moves. */
export function placeProject(
  tree: Tree,
  id: ProjectId,
  before: ProjectId | null,
): Tree {
  const project = tree.projects.find((p) => p.id === id);
  if (!project || before === id) return tree;
  const rest = tree.projects.filter((p) => p.id !== id);
  const at =
    before === null ? rest.length : rest.findIndex((p) => p.id === before);
  if (at === -1) return tree;
  const projects = [...rest.slice(0, at), project, ...rest.slice(at)];
  return sameOrder(projects, tree.projects) ? tree : { ...tree, projects };
}

/** Where Alt+Up or Alt+Down takes the tab: past the sibling above or below it, under the same planner or project. */
export function tabNudge(
  tree: Tree,
  id: TabId,
  step: 1 | -1,
): TabSpot | undefined {
  const tab = tree.tabs.find((t) => t.id === id);
  if (!tab) return undefined;
  const siblings = tree.tabs.filter(
    (t) => t.projectId === tab.projectId && t.parentId === tab.parentId,
  );
  const next = siblings[siblings.indexOf(tab) + step];
  return next && { kind: step === 1 ? "after" : "before", tab: next.id };
}

/** The project Alt+Up or Alt+Down puts the project in front of (`null` for the end), or nothing at either end. */
export function projectNudge(
  tree: Tree,
  id: ProjectId,
  step: 1 | -1,
): ProjectId | null | undefined {
  const at = tree.projects.findIndex((p) => p.id === id);
  if (at === -1) return undefined;
  if (step === -1) return tree.projects[at - 1]?.id;
  if (at + 1 >= tree.projects.length) return undefined;
  return tree.projects[at + 2]?.id ?? null;
}

// Windows folders (a drive letter or a UNC share) match in any case; elsewhere case and backslashes are part of the name.
function sameFolder(a: string, b: string): boolean {
  const windows = [a, b].some((path) => /^([a-z]:|\\\\)/i.test(path));
  const plain = (path: string) =>
    windows
      ? path.replace(/[\\/]+$/, "").toLowerCase()
      : path.replace(/\/+$/, "");
  return plain(a) === plain(b);
}

/** The first tab a move takes to another project whose folder it doesn't run in, the dragged one or a sub-tab it carries, so the user is asked first. */
export function crossesFolder(
  before: Tree,
  after: Tree,
  id: TabId,
): { project: Project; tab: TreeTab; folder: string } | undefined {
  const moved = [
    ...after.tabs.filter((t) => t.id === id),
    ...after.tabs.filter((t) => t.id !== id),
  ];
  for (const now of moved) {
    const was = before.tabs.find((t) => t.id === now.id);
    if (!was || was.projectId === now.projectId) continue;
    const project = after.projects.find((p) => p.id === now.projectId);
    const folder = now.launch.spec.cwd;
    if (project && folder !== null && !sameFolder(folder, project.folder))
      return { project, tab: now, folder };
  }
  return undefined;
}
