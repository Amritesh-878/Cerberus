import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import type { PanelPrefs } from "./accounts";
import {
  CHOICES,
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
} from "./harness";
import { EMPTY_VIEW, type LiveView, type Segment } from "./live";
import type { ProgramChoice } from "./pty";
import type { SavedTab, SavedTree } from "./saved";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\p1`;
const OTHER = String.raw`C:\code\p2`;
const RESET = Math.floor(Date.now() / 1000) + 7_200;

const [CLAUDE] = CHOICES;
const AGY: ProgramChoice = {
  ...(CLAUDE as ProgramChoice),
  id: "agy",
  label: "Antigravity CLI",
  program: String.raw`C:\agy\agy.exe`,
  imagePasteKey: null,
};

function tab(id: number, title: string, program: string): SavedTab {
  const account = program === "agy" ? null : 1;
  return {
    id,
    projectId: 1,
    parentId: null,
    title,
    program,
    cwd: FOLDER,
    account,
  };
}

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    tab(2, "gemini", "agy"),
    tab(3, "planner", "claude"),
    { ...tab(4, "elsewhere", "agy"), cwd: OTHER },
  ],
  nextId: 5,
};

function segment(set: Partial<Segment>): Segment {
  return {
    account: 0,
    used: null,
    resetsAt: null,
    asOf: null,
    lastReading: null,
    silent: false,
    ...set,
  };
}

const NOW = Date.now();
const VIEW: LiveView = {
  ...EMPTY_VIEW,
  tabs: [
    {
      tab: 2,
      account: null,
      chatName: null,
      context: 20,
      contextTokens: null,
      cacheExpiresAt: null,
      model: "Gemini",
      keptTheirs: false,
      outputs: [],
      tasks: [],
      done: [],
      finished: 0,
    },
  ],
  agy: {
    fiveHour: [segment({ used: 25, resetsAt: RESET, lastReading: NOW })],
    sevenDay: [
      segment({ used: 41, resetsAt: RESET + 86_400, lastReading: NOW }),
    ],
  },
};

async function app(
  panel: Partial<PanelPrefs> = {},
  live = true,
  core: Record<string, (args: unknown) => unknown> = {},
) {
  const pty = ptyCore();
  const calls: string[] = [];
  const writes: string[] = [];
  const profiles = {
    ...SAVED,
    live,
    panel: { ...SAVED.panel, open: true, ...panel },
  };
  const said = (name: string, answer: unknown) => () => {
    calls.push(name);
    return answer;
  };
  const root = await renderApp(() => profiles, {
    ...pty.core,
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
    set_panel: (args) => ({
      ...profiles,
      panel: field(args, "panel") as PanelPrefs,
      revision: 1,
    }),
    pty_write: (args) => {
      writes.push(String(field(args, "data")));
    },
    panel_changes: () => ({ kind: "notRepo" }),
    panel_connectors: said("claude servers", { servers: [], unreadable: [] }),
    panel_skills: said("claude skills", []),
    panel_agy_plugins: said("plugins", [
      { name: "notes", enabled: true, skills: ["draft", "sum"] },
      { name: "old", enabled: false, skills: [] },
    ]),
    panel_agy_servers: said("servers", [
      { name: "fs", enabled: true },
      { name: "off one", enabled: false },
    ]),
    live_dismiss_agy: said("dismiss", null),
    ...core,
  });
  return { root, calls, writes, spawned: pty.spawned };
}

function card(root: HTMLElement, title: string): HTMLElement {
  const found = [...root.querySelectorAll<HTMLElement>(".card")].find(
    (c) => c.querySelector(".card-title")?.textContent === title,
  );
  if (!found) throw new Error(`no ${title} card`);
  return found;
}

test("an Antigravity tab's Context shows its use, and Compact types /compact without Enter", async () => {
  const { root, writes } = await app();
  await open(root, "gemini");
  await emitEvent("live", VIEW);
  await settle();

  const context = card(root, "Context");
  expect(context.querySelector(".card-meta")?.textContent).toBe("20%");
  click(context, "Compact");
  await settle();
  expect(writes.join("")).toContain("\x1b[200~/compact\x1b[201~");
  expect(writes.join("")).not.toContain("\r");

  const [shown] = VIEW.tabs;
  await emitEvent("live", { ...VIEW, tabs: [{ ...shown, context: null }] });
  await settle();
  expect(context.textContent).toContain("Shows after the chat's first reply");
});

test("Usage on an Antigravity tab shows its own two limits, and no Claude account or tokens", async () => {
  const { root } = await app();
  await open(root, "gemini");
  await emitEvent("live", VIEW);
  await settle();

  const usage = card(root, "Usage");
  const rows = [...usage.querySelectorAll(".usage-row:not(.usage-row-head)")];
  expect(rows).toHaveLength(1);
  expect(rows[0]?.textContent).toMatch(/^Antigravity25%41%/);
  expect(usage.querySelectorAll(".pool-seg")).toHaveLength(2);
  expect(usage.querySelector(".usage-kept")?.textContent).toMatch(/^As of /);
  expect(usage.textContent).not.toContain("work");
  expect(usage.textContent).not.toContain("Tokens");

  await open(root, "planner");
  expect(card(root, "Usage").textContent).not.toContain("Antigravity");
});

test("with live cards off, Context and Usage say so on an Antigravity tab", async () => {
  const { root } = await app({}, false);
  await open(root, "gemini");

  for (const title of ["Context", "Usage"]) {
    expect(card(root, title).textContent).toContain(
      "Live cards are off in Settings",
    );
  }
});

test("Skills and Connectors list Antigravity's own, each on or off, and never ask Claude Code's", async () => {
  const { root, calls } = await app({ expanded: ["connectors"] });
  await open(root, "gemini");

  const rows = (title: string) =>
    [...card(root, title).querySelectorAll(".card-row")].map(
      (r) => r.textContent,
    );
  expect(rows("Skills")).toEqual(["notesdraft, sumon", "oldoff"]);
  expect(rows("Connectors")).toEqual(["fson", "off oneoff"]);
  expect(calls).toEqual(["plugins", "servers"]);
});

test("another folder's list never shows while this one's is read", async () => {
  const { root } = await app({ collapsed: ["connectors"] }, true, {
    panel_agy_plugins: (args) =>
      field(args, "folder") === OTHER
        ? new Promise(() => undefined)
        : [{ name: "notes", enabled: true, skills: [] }],
  });
  await open(root, "gemini");
  expect(card(root, "Skills").textContent).toContain("notes");

  await open(root, "elsewhere");

  expect(card(root, "Skills").textContent).not.toContain("notes");
  expect(card(root, "Skills").textContent).toContain("Reading…");
});

test("agy is asked for its lists only while their card is open", async () => {
  const { root, calls } = await app({ collapsed: ["skills", "connectors"] });
  await open(root, "gemini");
  await emitEvent("live", VIEW);
  await settle();
  expect(calls).toEqual([]);

  card(root, "Skills").querySelector<HTMLButtonElement>(".card-title")?.click();
  await settle();
  expect(calls).toEqual(["plugins"]);
});

test("a question from an Antigravity tab marks it as waiting until it is answered", async () => {
  const { root, spawned } = await app();
  await open(root, "gemini");
  await open(root, "planner");
  const waits = () => row(root, "gemini").classList.contains("waiting");

  emit(spawned, 0, { state: "working" }, { state: "asking" });
  await settle();
  expect(waits()).toBe(true);
  const says = () =>
    row(root, "gemini").querySelector(".mark")?.getAttribute("title");
  expect(says()).toBe("Needs your answer");

  await open(root, "gemini");
  await open(root, "planner");
  expect(waits()).toBe(true);

  emit(spawned, 0, { state: "working" });
  await settle();
  expect(waits()).toBe(false);

  emit(spawned, 0, { state: "idle" });
  await settle();
  expect(says()).toBe("Finished its turn");
});

test("Antigravity's low limit shows a bar with Dismiss and no move", async () => {
  const { root, calls } = await app({ collapsed: ["skills", "connectors"] });
  await open(root, "gemini");
  const warning = {
    account: 0,
    tab: 2,
    used: 92,
    resetsAt: RESET,
    asOf: NOW,
    offers: [],
  };
  await emitEvent("live", { ...VIEW, agyWarning: warning });
  await emitEvent("live-agy-warning", warning);
  await settle();

  const bar = root.querySelector<HTMLElement>(".live-warning");
  expect(bar?.textContent).toContain("Antigravity is at 92%, resets ");
  expect([...(bar?.querySelectorAll("button") ?? [])]).toHaveLength(1);
  expect(root.querySelector("[role=dialog]")).toBeNull();

  click(bar as HTMLElement, "Dismiss");
  await settle();
  expect(calls).toEqual(["dismiss"]);
});
