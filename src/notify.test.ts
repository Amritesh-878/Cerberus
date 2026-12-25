import { expect, test } from "vitest";

import { CHOICES } from "./harness";
import { toastFor } from "./notify";
import { tabFor } from "./tab";
import { addProject, addTab, emptyTree, renameTab, type Tree } from "./tree";

const CLAUDE = CHOICES[0];
const ACCOUNT = { id: 0, name: "someone@example.com", configDir: "C:\\h" };

function treeWith(inProject: boolean): [Tree, number] {
  const [withProject, id] = addProject(emptyTree(), String.raw`C:\code\alpha`);
  const tab = CLAUDE && tabFor(CLAUDE, { account: ACCOUNT, cwd: null });
  if (!tab) throw new Error("no tab");
  return addTab(
    inProject ? withProject : emptyTree(),
    { projectId: inProject ? id : null, parentId: null },
    tab,
  );
}

test("an untouched title names the program, never the account", () => {
  const [tree, tab] = treeWith(true);

  expect(toastFor({ kind: "finished" }, tree, tab)).toEqual({
    title: "Claude Code · alpha",
    body: "Waiting on you",
  });
});

test("only an Antigravity tab says whether its turn ended or it asks", () => {
  const [tree, tab] = treeWith(true);
  const agy = {
    ...tree,
    tabs: tree.tabs.map((t) => ({
      ...t,
      launch: { ...t.launch, program: "agy" },
    })),
  };
  const body = (kind: "finished" | "asking") =>
    toastFor({ kind }, agy, tab)?.body;

  expect(body("finished")).toBe("Finished its turn");
  expect(body("asking")).toBe("Needs your answer");
  expect(toastFor({ kind: "finished" }, tree, tab)?.body).toBe(
    "Waiting on you",
  );
});

test("a default title from before an account was renamed still drops the account", () => {
  const [tree, tab] = treeWith(true);
  const stale = {
    ...tree,
    tabs: tree.tabs.map((t) => ({
      ...t,
      title: "Claude Code · old@example.com",
    })),
  };

  expect(toastFor({ kind: "finished" }, stale, tab)?.title).toBe(
    "Claude Code · alpha",
  );
});

test("a renamed tab keeps its name, and a setup tab has no project", () => {
  const [tree, tab] = treeWith(false);

  expect(
    toastFor({ kind: "ended" }, renameTab(tree, tab, "planner"), tab),
  ).toEqual({ title: "planner", body: "The chat ended" });
});

test("a limit gives its reset time when it is known", () => {
  const [tree, tab] = treeWith(true);
  const at = new Date(2026, 10, 2, 18, 40).getTime() / 1000;

  expect(toastFor({ kind: "limited", resetsAt: null }, tree, tab)?.body).toBe(
    "Out of usage",
  );
  expect(
    toastFor({ kind: "limited", resetsAt: at }, tree, tab, "en-US")?.body,
  ).toBe("Out until 6:40 pm");
});

test("a tab that is gone gives no notification", () => {
  expect(toastFor({ kind: "finished" }, emptyTree(), 9)).toBeUndefined();
});
