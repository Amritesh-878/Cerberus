import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { Profiles } from "./accounts";
import {
  activeTitle,
  button,
  cleanup,
  click,
  emit,
  field,
  open,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
  sidebarTitles,
} from "./harness";
import { EMPTY_VIEW, type TabLive } from "./live";
import type { SavedTab, SavedTree } from "./saved";

const desktop = vi.hoisted(() => ({ sent: [] as unknown[] }));
vi.mock("@tauri-apps/plugin-notification", async (original) => ({
  ...(await original<typeof import("@tauri-apps/plugin-notification")>()),
  isPermissionGranted: () => Promise.resolve(true),
  sendNotification: (options: unknown) => {
    desktop.sent.push(options);
  },
}));

beforeEach(() => {
  desktop.sent = [];
});
afterEach(async () => {
  vi.restoreAllMocks();
  await cleanup();
});

const FOLDER = String.raw`C:\code\alpha`;
const NAME = "Fake parser fix";
const CLAUDE = "Claude Code · work";
const SHELL = "PowerShell · work";

function saved(id: number, title: string, program = "claude"): SavedTab {
  return {
    id,
    projectId: 1,
    parentId: null,
    title,
    program,
    cwd: FOLDER,
    account: 1,
  };
}

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    saved(2, CLAUDE),
    saved(3, "my own name"),
    saved(4, SHELL, "powershell"),
  ],
  nextId: 5,
};

async function app(options: { live?: boolean; moveFails?: boolean } = {}) {
  const pty = ptyCore();
  const saves: unknown[] = [];
  const calls: unknown[] = [];
  const profiles: Profiles = { ...SAVED, live: options.live ?? true };
  const root = await renderApp(() => profiles, {
    ...pty.core,
    tree_load: () => ({ tree: TREE, notice: null, ended: [] }),
    tree_save: (args) => {
      saves.push(args);
    },
    pty_write: (args) => {
      calls.push(args);
    },
    continue_on_account: (args) => {
      calls.push(args);
      if (options.moveFails) throw new Error("no room");
    },
  });
  return { root, saves, calls, spawned: pty.spawned };
}

function shown(tab: number, chatName: string | null): TabLive {
  return {
    tab,
    account: 1,
    chatName,
    context: null,
    contextTokens: null,
    cacheExpiresAt: null,
    model: null,
    keptTheirs: false,
    untold: false,
    outputs: [],
    tasks: [],
    done: [],
    finished: 0,
  };
}

/** The core's view, with these tabs' chats named so. */
async function named(...tabs: [number, string | null][]): Promise<void> {
  await emitEvent("live", {
    ...EMPTY_VIEW,
    tabs: tabs.map(([tab, name]) => shown(tab, name)),
  });
  await settle();
}

test("a Claude tab with its default name shows its chat's, and drops it with the chat", async () => {
  const { root, spawned } = await app();
  await open(root, CLAUDE);

  await named([2, null]);
  expect(activeTitle(root)).toBe(CLAUDE);

  await named([2, NAME]);
  expect(activeTitle(root)).toBe(NAME);
  expect(root.querySelector(".crumb-title")?.textContent).toBe(NAME);

  // `/clear` starts a chat with no name yet.
  await named([2, null]);
  expect(activeTitle(root)).toBe(CLAUDE);

  await named([2, NAME]);
  emit(spawned, 0, { exitCode: 0, ended: true });
  await settle();
  expect(activeTitle(root), "the ended chat's shell").toBe(CLAUDE);
});

test("a name the user gave stays, and naming a tab replaces its chat's", async () => {
  const { root } = await app();
  await open(root, "my own name");
  await named([2, NAME], [3, "Fake other chat"]);

  expect(sidebarTitles(root)).toEqual([NAME, "my own name", SHELL]);

  row(root, NAME)
    .querySelector(".tab-select")
    ?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  await settle();
  const input = root.querySelector<HTMLInputElement>(".tab-row input");
  if (!input) throw new Error("no rename field");
  expect(input.value, "chat text is never offered as the user's").toBe(CLAUDE);
  input.value = "parser";
  input.dispatchEvent(new InputEvent("input", { bubbles: true }));
  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
  );
  await settle();
  expect(sidebarTitles(root)).toEqual(["parser", "my own name", SHELL]);
});

test("a name is drawn as text, whatever is in it", async () => {
  const { root } = await app();
  await open(root, CLAUDE);

  await named([2, "<img src=x><b>Fake</b>"]);

  expect(activeTitle(root)).toBe("<img src=x><b>Fake</b>");
  expect(root.querySelector(".tab-title img, .crumb-title b")).toBeNull();
});

test("a moved chat keeps its name until the core reports it again", async () => {
  const { root } = await app();
  await named([2, NAME]);

  row(root, NAME).dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await named();
  expect(activeTitle(root)).toBe(NAME);

  // A new chat on the new account has none.
  await named([2, null]);
  expect(activeTitle(root)).toBe("Claude Code · personal");
});

test("a claude typed in a shell names its tab until it ends", async () => {
  const { root, spawned } = await app();
  await open(root, SHELL);
  // Its status line can come before the tab knows a chat runs in it.
  await named([4, NAME]);
  expect(activeTitle(root)).toBe(SHELL);

  emit(
    spawned,
    0,
    { chat: "started", cwd: null, wrapped: true, cli: "claude" },
    { chat: "kept" },
  );
  await settle();
  expect(activeTitle(root)).toBe(NAME);

  emit(spawned, 0, { chat: "ended", saved: true });
  await settle();
  expect(activeTitle(root)).toBe(CLAUDE);
});

test("the new tab box offers a planner by its chat's name", async () => {
  const { root } = await app();
  await open(root, "my own name");
  await named([2, NAME]);

  click(root, "New tab in alpha");
  await settle();

  expect(button(root, `Under ${NAME}`)).toBeDefined();
  expect(button(root, "Under my own name")).toBeDefined();
});

test("with live cards off a tab keeps its default name", async () => {
  const { root } = await app({ live: false });
  await open(root, CLAUDE);

  await named([2, NAME]);

  expect(activeTitle(root)).toBe(CLAUDE);
});

test("the name is in no save, notification, log, error or call to the core", async () => {
  const logs = (["log", "info", "warn", "error"] as const).map((level) =>
    vi.spyOn(console, level).mockImplementation(() => undefined),
  );
  const { root, saves, calls, spawned } = await app({ moveFails: true });
  await open(root, CLAUDE);
  await named([2, NAME]);
  await open(root, "my own name");

  emit(spawned, 0, { state: "working" }, { state: "idle" });
  await settle();
  const warning = {
    account: 1,
    tab: 2,
    used: 87,
    resetsAt: 4_102_444_800,
    asOf: 1,
    offers: [0],
  };
  await emitEvent("live", {
    ...EMPTY_VIEW,
    tabs: [shown(2, NAME)],
    warnings: [warning],
  });
  await emitEvent("live-warning", warning);
  await settle();
  await open(root, NAME);
  click(root.querySelector(".limit-popup") ?? root, "Not now");
  await settle();
  const show = button(root.querySelector(".live-warning") ?? root, "Show");
  expect(show.title).toBe(`Show the move options for ${NAME}`);
  show.click();
  await settle();
  const popup = root.querySelector(".limit-popup") ?? root;
  expect(popup.textContent).toContain(`Move ${NAME} to:`);
  click(popup, "Move to personal");
  await settle();

  expect(desktop.sent, "the turn and the warning").toHaveLength(2);
  expect(saves).not.toEqual([]);
  expect(calls.some((c) => field(c, "account") === 0)).toBe(true);
  const failed = root.querySelector('[aria-modal="true"]')?.textContent ?? "";
  expect(failed).toContain("no room");
  const said = [desktop.sent, saves, calls, spawned].map((all) =>
    JSON.stringify(all),
  );
  for (const text of [
    ...said,
    failed,
    ...logs.map((l) => String(l.mock.calls)),
  ])
    expect(text).not.toContain(NAME);
});
