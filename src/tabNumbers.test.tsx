import { afterEach, expect, test, vi } from "vitest";

import {
  CHOICES,
  cleanup,
  click,
  EMPTY,
  open,
  press,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import type { SavedTree } from "./saved";
import { HOLD_MS, tabNumber } from "./tabNumbers";

afterEach(async () => {
  vi.useRealTimers();
  await cleanup();
});

const FOLDER = String.raw`C:\code\alpha`;
const TREE: SavedTree = {
  projects: [
    { id: 1, name: "alpha", folder: FOLDER },
    { id: 2, name: "beta", folder: FOLDER },
  ],
  tabs: [
    {
      id: 3,
      projectId: 1,
      title: "planner",
      program: "claude",
      parentId: null,
    },
    { id: 4, projectId: 1, title: "coder", program: "claude", parentId: 3 },
    {
      id: 5,
      projectId: 2,
      title: "server",
      program: "powershell",
      parentId: null,
    },
  ].map((tab) => ({ ...tab, cwd: FOLDER, account: 1 })),
  nextId: 6,
};

async function app(shortcuts?: Record<string, (string | null)[]>) {
  const root = await renderApp(() => ({ ...SAVED, shortcuts }), {
    ...ptyCore().core,
    tree_load: () => ({ tree: TREE, ended: [], notice: null }),
  });
  await settle();
  return root;
}

const numbers = (root: HTMLElement) =>
  [...root.querySelectorAll(".tab-row")].map(
    (row) =>
      `${row.querySelector(".tab-title")?.textContent ?? ""} ${row.querySelector(".tab-number")?.textContent ?? "-"}`,
  );
const active = (root: HTMLElement) =>
  root.querySelector(".tab-row.active .tab-title")?.textContent;
const key = (type: string, init: KeyboardEventInit) =>
  window.dispatchEvent(
    new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init }),
  );
const digit = (n: number): KeyboardEventInit => ({
  key: String(n),
  code: `Digit${String(n)}`,
  ctrlKey: true,
});

test("a number goes to that row, sub-tabs counted, and one no tab has is left alone", async () => {
  const root = await app();
  await open(root, "planner");

  expect(key("keydown", digit(2))).toBe(false);
  await settle();
  expect(active(root)).toBe("coder");
  expect(key("keydown", digit(3))).toBe(false);
  await settle();
  expect(active(root)).toBe("server");
  // Not taken, so vim's Ctrl+6 still reaches vim here.
  expect(key("keydown", digit(6))).toBe(true);
  expect(active(root)).toBe("server");
});

test("holding the key shows the numbers, and anything else takes them away", async () => {
  const root = await app();
  vi.useFakeTimers();
  const hold = () => key("keydown", { key: "Control", ctrlKey: true });

  hold();
  vi.advanceTimersByTime(HOLD_MS - 1);
  expect(numbers(root)).toEqual(["planner -", "coder -", "server -"]);
  vi.advanceTimersByTime(1);
  expect(numbers(root)).toEqual(["planner 1", "coder 2", "server 3"]);
  key("keyup", { key: "Control" });
  expect(numbers(root)).toEqual(["planner -", "coder -", "server -"]);

  // A quick Ctrl+C, and AltGr, which Windows sends as Ctrl and Alt.
  for (const next of [
    { key: "c", ctrlKey: true },
    { key: "AltGraph", ctrlKey: true, altKey: true },
  ]) {
    hold();
    vi.advanceTimersByTime(HOLD_MS / 2);
    key("keydown", next);
    vi.advanceTimersByTime(HOLD_MS * 2);
    expect(numbers(root)).toEqual(["planner -", "coder -", "server -"]);
    key("keyup", { key: "Control" });
  }
});

test("a folded project's tabs have no number, and the rest move up", async () => {
  const root = await app();
  click(root, "alpha");
  await settle();

  key("keydown", digit(1));
  await settle();
  expect(active(root)).toBe("server");
});

test("setup's own tab shows no number, as the keys do nothing there", async () => {
  const root = await renderApp(() => EMPTY, {
    ...ptyCore().core,
    list_programs: () =>
      CHOICES.map((c) => (c.id === "claude" ? { ...c, program: null } : c)),
  });
  click(root, "Open in PowerShell");
  await settle();
  expect(numbers(root)).toHaveLength(1);
  vi.useFakeTimers();

  key("keydown", { key: "Control", ctrlKey: true });
  vi.advanceTimersByTime(HOLD_MS);
  expect(numbers(root)[0]).toMatch(/ -$/);
});

test("a shortcut the user gave the same keys wins, and an open dialog keeps them", async () => {
  const root = await app({ closeTab: ["Ctrl+2"] });
  await open(root, "planner");
  key("keydown", digit(2));
  await settle();
  expect(numbers(root)).toEqual(["coder -", "server -"]);

  press("?", { code: "Slash", ctrlKey: true, shiftKey: true });
  await settle();
  const was = active(root);
  expect(root.querySelector(".sheet")).not.toBeNull();
  key("keydown", digit(was === "coder" ? 3 : 1));
  key("keydown", digit(1));
  await settle();
  expect(active(root)).toBe(was);
});

test("the key is Cmd on a Mac and Ctrl elsewhere, alone, by the digit's place", () => {
  const none = {
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    metaKey: false,
  };
  const cmd = { ...none, key: "4", code: "Digit4", metaKey: true };
  const ctrl = { ...none, key: "4", code: "Digit4", ctrlKey: true };
  expect(tabNumber(cmd, "mac")).toBe(4);
  expect(tabNumber(ctrl, "mac")).toBeUndefined();
  expect(tabNumber(ctrl, "other")).toBe(4);
  expect(tabNumber(cmd, "linux")).toBeUndefined();
  // French: the key types an apostrophe without Shift.
  expect(tabNumber({ ...ctrl, key: "'" }, "other")).toBe(4);
  expect(
    tabNumber({ ...ctrl, key: "0", code: "Digit0" }, "other"),
  ).toBeUndefined();
  expect(tabNumber({ ...ctrl, shiftKey: true }, "other")).toBeUndefined();
  expect(tabNumber({ ...ctrl, altKey: true }, "other")).toBeUndefined();
});
