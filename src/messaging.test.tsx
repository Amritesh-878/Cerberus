import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { ARM_MS } from "./arming";
import {
  activeTitle,
  armed,
  cleanup,
  click,
  field,
  open,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import { type BridgeSnapshot, noteText, READ_SHOWN_MS } from "./messaging";
import type { SavedTree } from "./saved";

afterEach(cleanup);

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\p1` }],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: null,
      account: 0,
    },
    {
      id: 6,
      projectId: 1,
      parentId: null,
      title: "coder",
      program: "claude",
      cwd: null,
      account: 1,
    },
    {
      id: 7,
      projectId: 1,
      parentId: null,
      title: "shell",
      program: "powershell",
      cwd: null,
      account: 1,
    },
  ],
  nextId: 8,
};

function core(snapshot: BridgeSnapshot) {
  const pty = ptyCore();
  const decided: unknown[] = [];
  return {
    decided,
    core: {
      ...pty.core,
      tree_load: () => ({ tree: TREE, notice: null }),
      bridge_snapshot: () => snapshot,
      bridge_decide: (args: unknown) => {
        decided.push([field(args, "id"), field(args, "decision")]);
        return { how: "delivered", from: 3, to: 6 };
      },
    },
  };
}

const views = (root: HTMLElement) =>
  [...root.querySelectorAll<HTMLElement>(".tab-view")].map((v) =>
    [...v.classList].filter((c) => c !== "tab-view").join(" "),
  );

test("an approved message shows both chats side by side on the target", async () => {
  const app = core({
    pending: [
      {
        id: 1,
        from: 3,
        to: 6,
        text: "what is 2+2?",
        antigravity: false,
        toAntigravity: false,
      },
    ],
    notes: [],
    senderGone: [],
    services: [],
  });
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "coder");
  await open(root, "planner");

  expect(root.querySelector(".approval")?.textContent).toContain(
    "alpha / planner",
  );
  await armed();
  click(root, "Approve");
  await settle();

  expect(app.decided).toEqual([[1, { kind: "approve", text: "what is 2+2?" }]]);
  expect(activeTitle(root)).toBe("coder");
  expect(views(root)).toEqual(["shown split-left", "shown split-right"]);
  expect(root.querySelector(".split-bar")?.textContent).toContain(
    "alpha / planner and alpha / coder",
  );

  click(root, "Close split");
  await settle();
  expect(views(root)).toEqual(["", "shown"]);
});

const TWO_PROJECTS: SavedTree = {
  ...TREE,
  projects: [
    ...TREE.projects,
    { id: 2, name: "beta", folder: String.raw`C:\code\p2` },
  ],
  tabs: [
    ...TREE.tabs,
    {
      id: 8,
      projectId: 2,
      parentId: null,
      title: "other",
      program: "claude",
      cwd: null,
      account: 0,
    },
  ],
  nextId: 9,
};

const splitOf = (root: HTMLElement) =>
  root.querySelector(".split-bar") === null
    ? "none"
    : views(root)
        .map((v) =>
          v.includes("split-left")
            ? "L"
            : v.includes("split-right")
              ? "R"
              : "-",
        )
        .join("");

async function arrive(id: number, from: number, to: number): Promise<void> {
  await emitEvent("bridge", {
    pending: [
      { id, from, to, text: "hi", antigravity: false, toAntigravity: false },
    ],
    notes: [],
    senderGone: [],
    services: [],
  });
  await settle();
}

async function gone(): Promise<void> {
  await emitEvent("bridge", {
    pending: [],
    notes: [],
    senderGone: [],
    services: [],
  });
  await settle();
}

describe("a message's split", () => {
  // The popup's wait before it takes clicks still runs, on a clock the test moves.
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  async function start() {
    const replies: unknown[] = [];
    const pty = ptyCore();
    const root = await renderApp(() => SAVED, {
      ...pty.core,
      tree_load: () => ({ tree: TWO_PROJECTS, notice: null }),
      bridge_snapshot: () => ({
        pending: [],
        notes: [],
        senderGone: [],
        services: [],
      }),
      bridge_decide: () => replies.shift(),
      bridge_type_in: () => ({ how: "prefilled", from: 3, to: 6 }),
      bridge_discard: () => null,
    });
    const decide = async (choice: string, reply: unknown) => {
      replies.push(reply);
      await vi.advanceTimersByTimeAsync(ARM_MS);
      click(root, choice);
      await settle();
    };
    return { root, decide };
  }

  async function delivered({ decide }: Awaited<ReturnType<typeof start>>) {
    await arrive(1, 3, 6);
    await decide("Approve", { how: "delivered", from: 3, to: 6 });
    await gone();
  }

  /** Every tab started, on the planner, after the user closed the split a message had opened. */
  async function closedSplit() {
    const app = await start();
    await open(app.root, "planner");
    await delivered(app);
    await open(app.root, "other");
    await open(app.root, "shell");
    await open(app.root, "planner");
    click(app.root, "Close split");
    await settle();
    expect(splitOf(app.root)).toBe("none");
    return app;
  }

  // Views in tree order: planner, coder, shell, other; only started tabs have one.
  test("opens with a delivered message and outlives a tab and a project switch", async () => {
    const app = await start();
    const { root } = app;
    await open(root, "planner");

    await delivered(app);
    expect(activeTitle(root)).toBe("coder");
    expect(splitOf(root)).toBe("LR");

    await open(root, "other");
    expect(splitOf(root)).toBe("none");
    await open(root, "shell");
    expect(splitOf(root)).toBe("none");
    await open(root, "planner");
    expect(splitOf(root)).toBe("LR--");
  });

  test("stays closed after a rejected message", async () => {
    const { root, decide } = await closedSplit();
    await arrive(2, 6, 3);
    await decide("Reject", { how: "rejected" });
    await gone();
    expect(splitOf(root)).toBe("none");
  });

  test("stays closed after a message that failed", async () => {
    const { root, decide } = await closedSplit();
    await arrive(3, 3, 6);
    await decide("Approve", {
      how: "failed",
      reason: "the tab closed (fake)",
    });
    click(root, "Close");
    await gone();
    expect(splitOf(root)).toBe("none");
  });

  test("stays closed after a message its sender cancelled", async () => {
    const { root } = await closedSplit();
    // The message just leaves the queue.
    await arrive(4, 3, 6);
    await gone();
    expect(splitOf(root)).toBe("none");
  });

  test("opens again with an edited message typed into the target's input box", async () => {
    const { root, decide } = await closedSplit();
    await arrive(5, 3, 6);
    const box = root.querySelector<HTMLTextAreaElement>(".approval-text");
    if (box) box.value = "hello";
    box?.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    await decide("Approve edited", { how: "prefilled", from: 3, to: 6 });
    click(root, "Close");
    await gone();
    expect(splitOf(root)).toBe("LR--");
  });

  test("keeps its sides with a reply, and opens the other way round with one typed in after it was closed", async () => {
    const app = await start();
    const { root, decide } = app;
    for (const tab of ["other", "shell", "planner"]) await open(root, tab);
    await delivered(app);
    expect(activeTitle(root)).toBe("coder");

    await arrive(6, 6, 3);
    await decide("Approve", { how: "unconfirmed", id: 6, from: 6, to: 3 });
    await gone();
    expect(activeTitle(root)).toBe("planner");
    expect(splitOf(root)).toBe("LR--");

    click(root, "Close split");
    await settle();
    click(root, "Type it in instead");
    await settle();
    expect(splitOf(root)).toBe("RL--");
  });
});

test("closing the other half ends the split", async () => {
  const app = core({
    pending: [
      {
        id: 1,
        from: 3,
        to: 6,
        text: "hi",
        antigravity: false,
        toAntigravity: false,
      },
    ],
    notes: [],
    senderGone: [],
    services: [],
  });
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "coder");
  await open(root, "planner");
  await armed();
  click(root, "Approve");
  await settle();

  click(root, "Close planner");
  await settle();

  expect(root.querySelector(".split-bar")).toBeNull();
  expect(views(root)).toEqual(["shown"]);
});

test("a tab's note says when messages are prefill only or off", async () => {
  const app = core({
    pending: [],
    notes: [{ tab: 6, note: "prefillOnly", why: "version" }],
    senderGone: [],
    services: [],
  });
  const root = await renderApp(() => SAVED, app.core);

  await open(root, "coder");
  expect(root.querySelector(".messages-note")?.textContent).toBe(
    "messages: prefill only",
  );
  expect(root.querySelector(".messages-note")?.getAttribute("title")).toContain(
    "Cerberus doesn't know this Claude Code's inbox",
  );
  await open(root, "planner");
  expect(root.querySelector(".messages-note")).toBeNull();

  await emitEvent("bridge", {
    pending: [],
    notes: [{ tab: 3, note: "off" }],
    senderGone: [],
    services: [],
  });
  await settle();
  expect(root.querySelector(".messages-note")?.textContent).toBe(
    "messages off",
  );
});

test("a tab whose reply another chat read says so for a few seconds", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    const app = core({ pending: [], notes: [], senderGone: [], services: [] });
    const root = await renderApp(() => SAVED, app.core);
    await open(root, "coder");

    await emitEvent("bridge-read", {
      tab: 6,
      by: "personal · alpha / planner",
    });
    await settle();
    expect(root.querySelector(".messages-note")?.textContent).toBe(
      "Read by personal · alpha / planner",
    );

    await vi.advanceTimersByTimeAsync(READ_SHOWN_MS);
    expect(root.querySelector(".messages-note")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a second read of the same tab outlives the first one's timer", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    const app = core({ pending: [], notes: [], senderGone: [], services: [] });
    const root = await renderApp(() => SAVED, app.core);
    await open(root, "coder");
    const line = () => root.querySelector(".messages-note")?.textContent;

    await emitEvent("bridge-read", {
      tab: 6,
      by: "personal · alpha / planner",
    });
    await vi.advanceTimersByTimeAsync(READ_SHOWN_MS - 1000);
    await emitEvent("bridge-read", { tab: 6, by: "personal · alpha / other" });
    await vi.advanceTimersByTimeAsync(2000);
    expect(line()).toBe("Read by personal · alpha / other");

    await vi.advanceTimersByTimeAsync(READ_SHOWN_MS);
    expect(line()).toBeUndefined();
  } finally {
    vi.useRealTimers();
  }
});

test("a new waiting message from the core shows in the popup", async () => {
  const app = core({ pending: [], notes: [], senderGone: [], services: [] });
  const root = await renderApp(() => SAVED, app.core);
  expect(root.querySelector(".approval")).toBeNull();

  await emitEvent("bridge", {
    pending: [
      { id: 4, from: 6, to: 3, text: "4" },
      { id: 5, from: 6, to: 3, text: "and 5" },
    ],
    notes: [],
    senderGone: [],
    services: [],
  });
  await settle();

  expect(root.querySelector(".approval-count")?.textContent).toBe("1 of 2");
  expect(root.querySelector<HTMLTextAreaElement>(".approval-text")?.value).toBe(
    "4",
  );
});

test("the popup says so when the chat that sent its message is gone", async () => {
  const app = core({
    pending: [
      {
        id: 1,
        from: 3,
        to: 6,
        text: "hi",
        antigravity: false,
        toAntigravity: false,
      },
    ],
    notes: [],
    senderGone: [],
    services: [],
  });
  const root = await renderApp(() => SAVED, app.core);
  expect(root.querySelector(".approval-text")).not.toBeNull();

  await emitEvent("bridge", {
    pending: [],
    notes: [],
    senderGone: [1],
    services: [],
  });
  await settle();

  expect(root.querySelector(".approval")?.textContent).toContain(
    "The sending chat closed",
  );
  expect(app.decided).toEqual([]);
});

test("each prefill-only reason gets its own plain tooltip", () => {
  const titles = (["platform", "noInbox", "version", null] as const).map(
    (why) => noteText({ tab: 1, note: "prefillOnly", why }).title,
  );

  expect(titles[0]).toContain("works on Windows only");
  expect(titles[1]).toContain("has no inbox");
  expect(titles[2]).toContain("Update it and reopen the tab");
  expect(titles[3]).toContain("can't take them directly");
  expect(noteText({ tab: 1, note: "off" }).label).toBe("messages off");
});
