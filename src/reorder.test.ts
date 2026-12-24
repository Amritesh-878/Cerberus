import { expect, test } from "vitest";

import {
  crossesFolder,
  placeProject,
  placeTab,
  projectNudge,
  tabNudge,
} from "./reorder";
import { groups, type Tree, type TreeTab } from "./tree";

function tab(
  id: number,
  projectId: number,
  program: string,
  parentId: number | null = null,
): TreeTab {
  return {
    id,
    projectId,
    parentId,
    title: `tab ${String(id)}`,
    launch: {
      program,
      label: program,
      spec: {
        program,
        args: [],
        cwd: String.raw`C:\code\p${String(projectId)}`,
        account: null,
        dirs: [],
      },
      imagePasteKey: null,
      account: null,
      input: null,
      signIn: false,
    },
  };
}

/** alpha: planner 3 with sub-tab 4, shell 5. beta: planner 6, shell 7. */
function sample(): Tree {
  return {
    projects: [
      { id: 1, name: "alpha", folder: String.raw`C:\code\p1` },
      { id: 2, name: "beta", folder: String.raw`C:\code\p2` },
    ],
    tabs: [
      tab(3, 1, "claude"),
      tab(4, 1, "claude", 3),
      tab(5, 1, "powershell"),
      tab(6, 2, "claude"),
      tab(7, 2, "powershell"),
    ],
    nextId: 8,
  };
}

// Each project's rows, a sub-tab as a negative id.
function ids(tree: Tree): number[][] {
  return groups(tree).map((g) =>
    g.rows.map((r) => (r.sub ? -r.tab.id : r.tab.id)),
  );
}

test("a tab moves before or after a sibling", () => {
  expect(ids(placeTab(sample(), 5, { kind: "before", tab: 3 }))).toEqual([
    [5, 3, -4],
    [6, 7],
  ]);
  expect(ids(placeTab(sample(), 3, { kind: "after", tab: 5 }))).toEqual([
    [5, 3, -4],
    [6, 7],
  ]);
});

test("a tab dropped into a planner becomes its last sub-tab, and a sub-tab moves out the same way", () => {
  const under = placeTab(sample(), 5, { kind: "into", tab: 3 });
  expect(ids(under)).toEqual([
    [3, -4, -5],
    [6, 7],
  ]);
  expect(ids(placeTab(under, 5, { kind: "before", tab: 4 }))).toEqual([
    [3, -5, -4],
    [6, 7],
  ]);
  expect(ids(placeTab(under, 4, { kind: "after", tab: 3 }))).toEqual([
    [3, -5, 4],
    [6, 7],
  ]);
});

test("a tab moves to another project's end, a planner taking its sub-tabs along with their folders", () => {
  const moved = placeTab(sample(), 3, { kind: "end", project: 2 });

  expect(ids(moved)).toEqual([[5], [6, 7, 3, -4]]);
  const coder = moved.tabs.find((t) => t.id === 4);
  expect(coder?.projectId).toBe(2);
  expect(coder?.launch.spec.cwd).toBe(String.raw`C:\code\p1`);
});

test.each([
  ["a planner with sub-tabs into another planner", 3, { kind: "into", tab: 6 }],
  ["a planner with sub-tabs beside a sub-tab", 3, { kind: "before", tab: 4 }],
  ["a tab into a shell", 6, { kind: "into", tab: 7 }],
  ["a tab onto itself", 5, { kind: "before", tab: 5 }],
  ["a tab to where it already is", 5, { kind: "after", tab: 3 }],
  ["a tab to a project that is gone", 5, { kind: "end", project: 9 }],
  ["a tab that is gone", 99, { kind: "before", tab: 3 }],
] as const)("%s changes nothing", (_name, id, spot) => {
  const tree = sample();
  expect(placeTab(tree, id, spot)).toBe(tree);
});

test("a setup tab stays out of projects", () => {
  const tree = sample();
  tree.tabs.push({ ...tab(8, 1, "claude"), projectId: null });
  expect(placeTab(tree, 8, { kind: "end", project: 1 })).toBe(tree);
});

test("a project moves in front of another or to the end", () => {
  const tree = sample();
  tree.projects.push({ id: 9, name: "gamma", folder: String.raw`C:\code\p9` });
  const names = (t: Tree) => t.projects.map((p) => p.name);

  expect(names(placeProject(tree, 9, 1))).toEqual(["gamma", "alpha", "beta"]);
  expect(names(placeProject(tree, 1, null))).toEqual([
    "beta",
    "gamma",
    "alpha",
  ]);
  expect(placeProject(tree, 1, 2)).toBe(tree);
  expect(placeProject(tree, 1, 1)).toBe(tree);
});

test("Alt+Up and Alt+Down move a tab past its sibling and stop at either end", () => {
  const tree = sample();
  const nudged = (id: number, step: 1 | -1) => {
    const spot = tabNudge(tree, id, step);
    return spot && ids(placeTab(tree, id, spot));
  };

  expect(nudged(5, -1)).toEqual([
    [5, 3, -4],
    [6, 7],
  ]);
  expect(nudged(3, 1)).toEqual([
    [5, 3, -4],
    [6, 7],
  ]);
  expect(tabNudge(tree, 3, -1)).toBeUndefined();
  expect(tabNudge(tree, 4, 1)).toBeUndefined();
  // The last tab of one project does not move into the next.
  expect(tabNudge(tree, 5, 1)).toBeUndefined();
});

test("Alt+Up and Alt+Down move a project past its neighbour", () => {
  const tree = sample();
  tree.projects.push({ id: 9, name: "gamma", folder: String.raw`C:\code\p9` });

  expect(projectNudge(tree, 2, -1)).toBe(1);
  expect(projectNudge(tree, 1, 1)).toBe(9);
  expect(projectNudge(tree, 2, 1)).toBeNull();
  expect(projectNudge(tree, 1, -1)).toBeUndefined();
  expect(projectNudge(tree, 9, 1)).toBeUndefined();
});

test("a move to a project in another folder is asked about first", () => {
  const tree = sample();
  const across = placeTab(tree, 5, { kind: "end", project: 2 });
  const within = placeTab(tree, 5, { kind: "before", tab: 3 });

  expect(crossesFolder(tree, across, 5)).toEqual({
    project: tree.projects[1],
    tab: across.tabs.find((t) => t.id === 5),
    folder: String.raw`C:\code\p1`,
  });
  expect(crossesFolder(tree, within, 5)).toBeUndefined();
  // A tab already running in the other project's folder, in any case or with a trailing slash, moves without asking.
  const home = {
    ...across,
    projects: across.projects.map((p) =>
      p.id === 2 ? { ...p, folder: "C:\\Code\\P1\\" } : p,
    ),
  };
  expect(crossesFolder(tree, home, 5, "other")).toBeUndefined();
});

// The tree with one tab's folder changed, as Edit environment does.
function inFolder(tree: Tree, id: number, cwd: string): Tree {
  return {
    ...tree,
    tabs: tree.tabs.map((t) =>
      t.id === id
        ? { ...t, launch: { ...t.launch, spec: { ...t.launch.spec, cwd } } }
        : t,
    ),
  };
}

test("a planner whose own folder is the new project's still asks for a sub-tab it carries from elsewhere", () => {
  const tree = inFolder(
    inFolder(sample(), 3, String.raw`C:\code\p2`),
    4,
    "C:\\wt\\login",
  );
  const moved = placeTab(tree, 3, { kind: "end", project: 2 });

  expect(crossesFolder(tree, moved, 3)).toMatchObject({
    tab: { id: 4 },
    folder: "C:\\wt\\login",
  });
});

test("on Linux, folders that differ only in case are two folders", () => {
  const tree = {
    ...inFolder(sample(), 5, "/work/Repo"),
    projects: sample().projects.map((p) =>
      p.id === 2 ? { ...p, folder: "/work/repo" } : p,
    ),
  };
  const moved = placeTab(tree, 5, { kind: "end", project: 2 });

  expect(crossesFolder(tree, moved, 5, "linux")?.folder).toBe("/work/Repo");
  expect(crossesFolder(tree, moved, 5, "mac")).toBeUndefined();
  const slashed = inFolder(moved, 5, String.raw`/work/Repo\dir`);
  const named = {
    ...slashed,
    projects: slashed.projects.map((p) =>
      p.id === 2 ? { ...p, folder: String.raw`/work/repo\dir` } : p,
    ),
  };
  expect(crossesFolder(tree, named, 5, "linux")?.folder).toBe(
    String.raw`/work/Repo\dir`,
  );
});
