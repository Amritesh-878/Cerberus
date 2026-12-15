import { mockIPC } from "@tauri-apps/api/mocks";
import { createRoot, createSignal } from "solid-js";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { SignIn } from "./accounts";
import {
  button,
  CHOICES,
  cleanup,
  field,
  open,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import {
  createLoginWatch,
  loginChangeText,
  type LoginWatch,
} from "./loginWatch";
import type { SavedTree } from "./saved";
import { tabFor } from "./tab";
import type { TreeTab } from "./tree";

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
});

afterEach(async () => {
  vi.useRealTimers();
  await cleanup();
});

const OLD: SignIn = {
  mark: "m1",
  shown: "old@example.com · Pro",
  email: "old@example.com",
};
const NEW: SignIn = {
  mark: "m2",
  shown: "new@example.com · Max",
  email: "new@example.com",
};

test("only another login is news, said with the old email", () => {
  expect(loginChangeText("Main", OLD, NEW)).toBe(
    "Main is now signed in to new@example.com · Max (was old@example.com). All Main tabs use this login. To use another account for a chat, use Move to.",
  );
  // The same ids with another email or plan shown are the same login.
  expect(
    loginChangeText("Main", OLD, { ...OLD, shown: "x@example.com" }),
  ).toBeUndefined();
  expect(loginChangeText("Main", OLD, null)).toBeUndefined();
  expect(loginChangeText("Main", null, { ...NEW, shown: null })).toBe(
    "Main is now signed in to another login. All Main tabs use this login. To use another account for a chat, use Move to.",
  );
});

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\alpha` }],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: null,
      account: 1,
    },
    {
      id: 4,
      projectId: 1,
      parentId: null,
      title: "coder",
      program: "claude",
      cwd: null,
      account: 0,
    },
  ],
  nextId: 5,
};

async function watching() {
  const logins = new Map<number, SignIn | null>([
    [0, OLD],
    [1, OLD],
  ]);
  const asked: unknown[] = [];
  const root = await renderApp(() => SAVED, {
    ...ptyCore().core,
    tree_load: () => ({ tree: TREE, notice: null }),
    account_sign_in: (args: unknown) => {
      asked.push(field(args, "id"));
      return logins.get(Number(field(args, "id"))) ?? null;
    },
  });
  await open(root, "planner");
  await settle();
  return { root, logins, asked };
}

const bar = (root: HTMLElement) =>
  root.querySelector(".login-change span")?.textContent;

test("a login changed outside a sign-in tab shows once on that account's tabs, until dismissed", async () => {
  const { root, logins } = await watching();
  await vi.advanceTimersByTimeAsync(10_000);
  expect(bar(root)).toBeUndefined();

  logins.set(1, NEW);
  await vi.advanceTimersByTimeAsync(10_000);
  await settle();

  expect(bar(root)).toContain("work is now signed in to new@example.com · Max");
  // Account 0's tab has its own login, so it shows nothing.
  await open(root, "coder");
  expect(bar(root)).toBeUndefined();
  await open(root, "planner");
  button(root.querySelector(".login-change") ?? root, "Dismiss").click();
  await settle();
  expect(bar(root)).toBeUndefined();

  // The same login on later checks is not told again.
  await vi.advanceTimersByTimeAsync(30_000);
  await settle();
  expect(bar(root)).toBeUndefined();
});

function createTestWatch(tabs: () => TreeTab[]) {
  const logins = new Map<number, SignIn | null>([[1, OLD]]);
  const asked: number[] = [];
  // While `hold.on`, a read waits until `hold.release()` and returns the login the folder has then.
  const waiting: (() => void)[] = [];
  const hold = {
    on: false,
    release: () => {
      for (const go of waiting.splice(0)) go();
    },
  };
  mockIPC((cmd, args) => {
    if (cmd !== "account_sign_in") return null;
    const id = Number(field(args, "id"));
    asked.push(id);
    if (!hold.on) return logins.get(id) ?? null;
    return new Promise((answer) => {
      waiting.push(() => {
        answer(logins.get(id) ?? null);
      });
    });
  });
  let watch: LoginWatch | undefined;
  const stop = createRoot((dispose) => {
    watch = createLoginWatch({ tabs, accounts: () => SAVED.accounts });
    return dispose;
  });
  return { logins, asked, stop, watch: () => watch, hold };
}

const CLAUDE = CHOICES.find((c) => c.id === "claude") ?? CHOICES[0];

function claudeTab(id: number, account: number, signIn = false): TreeTab {
  const tab =
    CLAUDE &&
    tabFor(CLAUDE, {
      account: SAVED.accounts.find((a) => a.id === account) ?? null,
      cwd: null,
      signIn,
    });
  if (!tab) throw new Error("no tab");
  return {
    id,
    projectId: signIn ? null : 1,
    parentId: null,
    title: "t",
    launch: tab,
  };
}

test("a sign-in tab's own login is the one asked for, so it is not told", async () => {
  const { logins, stop, watch } = createTestWatch(() => [
    claudeTab(3, 1),
    claudeTab(9, 1, true),
  ]);
  await vi.advanceTimersByTimeAsync(10_000);
  logins.set(1, NEW);
  await vi.advanceTimersByTimeAsync(10_000);

  expect(watch()?.changes().size).toBe(0);
  stop();
});

test("a sign-in tab closed between two checks still counts as asked for", async () => {
  const [tabs, setTabs] = createSignal<TreeTab[]>([claudeTab(3, 1)]);
  const { logins, stop, watch } = createTestWatch(() => tabs());
  await vi.advanceTimersByTimeAsync(10_000);

  setTabs([claudeTab(3, 1), claudeTab(9, 1, true)]);
  await vi.advanceTimersByTimeAsync(2_000);
  logins.set(1, NEW);
  setTabs([claudeTab(3, 1)]);
  await vi.advanceTimersByTimeAsync(10_000);

  expect(watch()?.changes().size).toBe(0);
  stop();
});

test("a change made after a sign-in tab closed is told, though the tab was open at the last check", async () => {
  const [tabs, setTabs] = createSignal<TreeTab[]>([
    claudeTab(3, 1),
    claudeTab(9, 1, true),
  ]);
  const { logins, stop, watch } = createTestWatch(() => tabs());
  await vi.advanceTimersByTimeAsync(10_000);
  // Signed in through the tab, seen at a check while it is open.
  logins.set(1, NEW);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(watch()?.changes().size).toBe(0);

  setTabs([claudeTab(3, 1)]);
  await vi.advanceTimersByTimeAsync(1_000);
  logins.set(1, { mark: "m3", shown: "third@example.com", email: null });
  await vi.advanceTimersByTimeAsync(10_000);

  expect(watch()?.changes().get(1)).toContain(
    "third@example.com (was new@example.com)",
  );
  stop();
});

test("a sign-in tab's confirmed login is the baseline even when another lands before any read", async () => {
  const [tabs, setTabs] = createSignal<TreeTab[]>([
    claudeTab(3, 1),
    claudeTab(9, 1, true),
  ]);
  const { logins, stop, watch } = createTestWatch(() => tabs());
  await vi.advanceTimersByTimeAsync(10_000);

  // The tab saw NEW arrive and hands it over as it closes; C lands before the watcher reads anything.
  watch()?.confirmed(1, NEW);
  setTabs([claudeTab(3, 1)]);
  logins.set(1, { mark: "m3", shown: "third@example.com", email: null });
  await vi.advanceTimersByTimeAsync(10_000);

  expect(watch()?.changes().get(1)).toContain(
    "third@example.com (was new@example.com)",
  );
  stop();
});

test("a check that began before a sign-in tab handed over its login is dropped, so a later change is still told", async () => {
  const [tabs, setTabs] = createSignal<TreeTab[]>([
    claudeTab(3, 1),
    claudeTab(9, 1, true),
  ]);
  const { logins, stop, watch, hold } = createTestWatch(() => tabs());
  await vi.advanceTimersByTimeAsync(10_000);

  // A check starts while the tab is open and its read waits.
  hold.on = true;
  logins.set(1, NEW);
  await vi.advanceTimersByTimeAsync(10_000);
  watch()?.confirmed(1, NEW);
  setTabs([claudeTab(3, 1)]);
  // An outside change lands, then the old read returns it.
  logins.set(1, { mark: "m3", shown: "third@example.com", email: null });
  hold.on = false;
  hold.release();
  await vi.advanceTimersByTimeAsync(10_000);

  expect(watch()?.changes().get(1)).toContain(
    "third@example.com (was new@example.com)",
  );
  stop();
});

test("a notice whose login was replaced goes, and one still current stays", async () => {
  const [tabs, setTabs] = createSignal<TreeTab[]>([claudeTab(3, 1)]);
  const { logins, stop, watch } = createTestWatch(() => tabs());
  await vi.advanceTimersByTimeAsync(10_000);
  logins.set(1, NEW);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(watch()?.changes().get(1)).toContain("new@example.com");
  await vi.advanceTimersByTimeAsync(10_000);
  expect(watch()?.changes().size, "the same login keeps it").toBe(1);

  // Signed in again through a sign-in tab: the old notice no longer says what is true.
  setTabs([claudeTab(3, 1), claudeTab(9, 1, true)]);
  logins.set(1, { mark: "m3", shown: "third@example.com", email: null });
  await vi.advanceTimersByTimeAsync(10_000);
  expect(watch()?.changes().size).toBe(0);
  stop();
});

test("only accounts that open tabs use are read", async () => {
  const { asked, stop } = createTestWatch(() => [claudeTab(3, 1)]);
  await vi.advanceTimersByTimeAsync(20_000);

  expect(asked.length).toBeGreaterThan(1);
  expect(new Set(asked)).toEqual(new Set([1]));
  stop();
});
