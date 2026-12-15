import { batch, createSignal } from "solid-js";

import { placeProject, placeTab, type TabSpot } from "./reorder";
import type { StageDrag, TabDragEvents } from "./tabDrag";
import { isPlanner, type ProjectId, type TabId, type Tree } from "./tree";

/** How a row shows where the dragged tab would land. */
export type DropMark = "before" | "after" | "into";

function over(box: DOMRect, x: number, y: number): boolean {
  return x >= box.left && x < box.right && y >= box.top && y < box.bottom;
}

/** The spot under the pointer among the rows on screen: a row's upper half goes before it, its lower half under it when it is a planner, else after it; a project's header takes the tab to its end. */
export function spotAt(
  list: HTMLElement,
  tree: Tree,
  id: TabId,
  x: number,
  y: number,
): TabSpot | undefined {
  if (!over(list.getBoundingClientRect(), x, y)) return undefined;
  for (const row of list.querySelectorAll<HTMLElement>(".tab-row[data-tab]")) {
    const box = row.getBoundingClientRect();
    if (y < box.top || y >= box.bottom) continue;
    const tab = Number(row.dataset.tab);
    if (y < box.top + box.height / 2) return { kind: "before", tab };
    const target = tree.tabs.find((t) => t.id === tab);
    const parents = !tree.tabs.some((t) => t.parentId === id);
    return target && isPlanner(target) && parents && tab !== id
      ? { kind: "into", tab }
      : { kind: "after", tab };
  }
  for (const head of list.querySelectorAll<HTMLElement>(
    "[data-project] > .project",
  )) {
    const box = head.getBoundingClientRect();
    if (y < box.top || y >= box.bottom) continue;
    const project = Number(head.parentElement?.dataset.project);
    return { kind: "end", project };
  }
  return undefined;
}

/** The project whose upper half is below `y`, so a dragged project lands in front of it; `null` is the end. */
export function projectAt(list: HTMLElement, y: number): ProjectId | null {
  const sections = [
    ...list.querySelectorAll<HTMLElement>("section[data-project]"),
  ];
  const found = sections.find((section) => {
    const box = section.getBoundingClientRect();
    return y < box.top + box.height / 2;
  });
  return found ? Number(found.dataset.project) : null;
}

/** Drags of tabs and projects in the sidebar; a tab let go outside it goes on to the chat area, as a split. */
export function createSidebarDrag(options: {
  tree: () => Tree;
  stage: (id: TabId) => StageDrag | undefined;
  onPlaceTab: (id: TabId, spot: TabSpot) => void;
  onPlaceProject: (id: ProjectId, before: ProjectId | null) => void;
}) {
  let sidebar: HTMLElement | undefined;
  let list: HTMLElement | undefined;
  const [tabDrop, setTabDrop] = createSignal<{
    id: TabId;
    spot: TabSpot | undefined;
  }>();
  const [projectDrop, setProjectDrop] = createSignal<{
    id: ProjectId;
    before: ProjectId | null | undefined;
  }>();
  const inSidebar = (x: number, y: number) =>
    sidebar !== undefined && over(sidebar.getBoundingClientRect(), x, y);
  // Only a spot that changes the tree is offered, so the line never promises a move that does nothing.
  const tabSpot = (id: TabId, x: number, y: number) => {
    const spot = list && spotAt(list, options.tree(), id, x, y);
    const tree = options.tree();
    return spot && placeTab(tree, id, spot) !== tree ? spot : undefined;
  };
  const projectSpot = (id: ProjectId, x: number, y: number) => {
    if (!list || !inSidebar(x, y)) return undefined;
    const before = projectAt(list, y);
    const tree = options.tree();
    return placeProject(tree, id, before) !== tree ? before : undefined;
  };

  const tab = (id: TabId): TabDragEvents => {
    const stage = options.stage(id);
    return {
      move: (x, y) => {
        const here = inSidebar(x, y);
        batch(() => {
          setTabDrop({ id, spot: here ? tabSpot(id, x, y) : undefined });
          stage?.move(x, y, here);
        });
      },
      drop: (x, y) => {
        setTabDrop(undefined);
        if (!inSidebar(x, y)) {
          stage?.drop(x, y);
          return;
        }
        stage?.cancel();
        const spot = tabSpot(id, x, y);
        if (spot) options.onPlaceTab(id, spot);
      },
      cancel: () => {
        setTabDrop(undefined);
        stage?.cancel();
      },
    };
  };

  const project = (id: ProjectId): TabDragEvents => ({
    move: (x, y) => setProjectDrop({ id, before: projectSpot(id, x, y) }),
    drop: (x, y) => {
      setProjectDrop(undefined);
      const before = projectSpot(id, x, y);
      if (before !== undefined) options.onPlaceProject(id, before);
    },
    cancel: () => {
      setProjectDrop(undefined);
    },
  });

  /** The line or outline a tab row shows; after a planner the line goes under its last sub-tab. */
  const tabMark = (row: TabId): DropMark | undefined => {
    const spot = tabDrop()?.spot;
    if (!spot || spot.kind === "end") return undefined;
    if (spot.kind !== "after") return row === spot.tab ? spot.kind : undefined;
    const last = options
      .tree()
      .tabs.filter((t) => t.parentId === spot.tab)
      .at(-1);
    return row === (last?.id ?? spot.tab) ? "after" : undefined;
  };
  const headerMarked = (id: ProjectId) => {
    const spot = tabDrop()?.spot;
    return spot?.kind === "end" && spot.project === id;
  };
  /** The line a project's section shows: above it, or below the last one for the end. */
  const projectMark = (id: ProjectId): "before" | "after" | undefined => {
    const drop = projectDrop();
    if (drop?.before === undefined) return undefined;
    if (drop.before === id) return "before";
    const last = options.tree().projects.at(-1);
    return drop.before === null && last?.id === id ? "after" : undefined;
  };

  return {
    setSidebar: (el: HTMLElement) => {
      sidebar = el;
    },
    setList: (el: HTMLElement) => {
      list = el;
    },
    tab,
    project,
    tabMark,
    headerMarked,
    projectMark,
    draggingTab: (id: TabId) => tabDrop()?.id === id,
    draggingProject: (id: ProjectId) => projectDrop()?.id === id,
  };
}
