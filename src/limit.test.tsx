import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import {
  cleanup,
  click,
  emit,
  field,
  open,
  press,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import { resetText } from "./board";
import type { SavedTree } from "./saved";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\alpha`;
const RESET = 1_900_000_000;
const SEEN = (RESET - 600) * 1000;
const PASTED = "\x1b[200~continue\x1b[201~";

/** One project with a Claude tab on "work" (account 1); "personal" (0) is below the line. */
const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    {
      id: 2,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: FOLDER,
      account: 1,
    },
  ],
  nextId: 3,
};

function limitCore(offers: number[] = [0]) {
  const pty = ptyCore();
  const calls: { cmd: string; args: unknown }[] = [];
  const writes: string[] = [];
  const record = (cmd: string, answer: (args: unknown) => unknown) => ({
    [cmd]: (args: unknown) => {
      calls.push({ cmd, args });
      return answer(args);
    },
  });
  return {
    pty,
    calls,
    writes,
    moves: () =>
      calls.filter((c) => c.cmd === "continue_on_account").map((c) => c.args),
    core: {
      ...pty.core,
      tree_load: () => ({ tree: TREE, notice: null }),
      account_status: () => ({
        state: "loggedIn",
        summary: "user@example.com · Pro",
      }),
      pty_write: (args: unknown) => {
        writes.push(String(field(args, "data")));
      },
      ...record("live_offers", () => offers),
      ...record("continue_on_account", () => null),
    },
  };
}

function popup(): HTMLElement | null {
  return document.querySelector<HTMLElement>(".limit-popup");
}

async function hitLimit(
  env: ReturnType<typeof limitCore>,
  nth = 0,
): Promise<void> {
  emit(env.pty.spawned, nth, { state: "limited", resetsAt: RESET });
  await settle();
  await settle();
}

test("a chat hitting its limit gets one popup per window, offering only accounts below the line", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");

  await hitLimit(env);

  expect(
    field(env.calls.find((c) => c.cmd === "live_offers")?.args, "account"),
  ).toBe(1);
  expect(popup()?.textContent).toContain("work is out until");
  expect(popup()?.textContent).toContain("Move planner to:");
  const buttons = [...(popup()?.querySelectorAll("button") ?? [])].map((b) =>
    b.textContent.trim(),
  );
  expect(buttons).toEqual(["personal", "Not now"]);
  // The stopping warning is read with the question, since the first button moves at once.
  const described = (popup()?.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent ?? "")
    .join(" ");
  expect(described).toContain("Move planner to:");
  expect(described).toContain("Stops anything it started.");
  expect(
    [...(popup()?.querySelectorAll("button") ?? [])].every((b) =>
      b.classList.contains("secondary"),
    ),
  ).toBe(true);
  expect(env.moves()).toEqual([]);

  click(popup() ?? root, "Not now");
  await settle();
  await hitLimit(env);

  expect(popup()).toBeNull();
  expect(env.moves()).toEqual([]);
  expect(env.writes).toEqual([]);
});

test("the popup names an offered account in another organization, since Claude rereads the chat there", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, {
    ...env.core,
    account_logins: () => [
      { id: 0, sameAs: null, organization: 0 },
      { id: 1, sameAs: null, organization: 1 },
    ],
  });
  await open(root, "planner");

  await hitLimit(env);

  expect(popup()?.textContent).toContain(
    "Other organization (personal): Claude rereads the chat, so it starts slower.",
  );
});

test("Continue moves the chat, and continue is typed as a paste only once the new chat is idle, never sent", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  await hitLimit(env);

  click(popup() ?? root, "Move to personal");
  await settle();
  await settle();

  expect(popup()).toBeNull();
  expect(env.moves()).toEqual([{ tab: 2, account: 0 }]);
  const restarted = env.pty.spawned.length - 1;
  expect(field(env.pty.spawned[restarted], "account")).toBe(0);
  expect(env.writes).toEqual([]);

  // The core's first report of a resumed chat is idle, with no turn before it.
  emit(env.pty.spawned, restarted, { state: "idle" });
  await settle();

  expect(env.writes).toEqual([PASTED]);
  expect(env.writes.join("")).not.toContain("\r");
  expect(root.querySelector(".mark.limited")).toBeNull();
  expect(popup()).toBeNull();
});

test("the old account's full meter opens no second popup over a chat that moved off it", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "limited", resetsAt: null });
  await settle();
  await settle();
  click(popup() ?? root, "Move to personal");
  await settle();
  await settle();
  emit(env.pty.spawned, env.pty.spawned.length - 1, { state: "idle" });
  await settle();

  await emitEvent("live", {
    tabs: [],
    meters: [],
    pool: { fiveHour: [], sevenDay: [] },
    warnings: [
      {
        account: 1,
        tab: 2,
        used: 100,
        resetsAt: RESET,
        asOf: SEEN,
        offers: [0],
      },
    ],
  });
  await settle();

  expect(popup()).toBeNull();
});

test("a real limit on the account a chat moved to still opens its popup", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  await hitLimit(env);
  click(popup() ?? root, "Move to personal");
  await settle();
  await settle();
  const moved = env.pty.spawned.length - 1;
  emit(env.pty.spawned, moved, { state: "idle" });
  await settle();

  emit(
    env.pty.spawned,
    moved,
    { state: "working" },
    { state: "limited", resetsAt: null },
  );
  await settle();
  await settle();

  expect(popup()?.textContent).toContain("personal is out");
});

test("no account below the line offers no move, only Not now", async () => {
  const env = limitCore([]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");

  await hitLimit(env);

  expect(popup()?.textContent).toContain(
    "No other signed-in account is under 85%",
  );
  const buttons = [...(popup()?.querySelectorAll("button") ?? [])].map((b) =>
    b.textContent.trim(),
  );
  expect(buttons).toEqual(["Not now"]);
});

test("a Continue on from the tab's menu types nothing after the move", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");

  root.querySelector<HTMLButtonElement>(".account-pill")?.click();
  await settle();
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();
  await settle();
  const restarted = env.pty.spawned.length - 1;
  emit(env.pty.spawned, restarted, { state: "idle" });
  await settle();

  expect(env.moves()).toEqual([{ tab: 2, account: 0 }]);
  expect(env.writes).toEqual([]);
});

test("a move from the low-limit popup types continue too, in one click", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  const warning = {
    account: 1,
    tab: 2,
    used: 90,
    resetsAt: RESET,
    asOf: SEEN,
    offers: [0],
  };
  await emitEvent("live", {
    tabs: [],
    meters: [],
    pool: { fiveHour: [], sevenDay: [] },
    warnings: [warning],
  });
  await emitEvent("live-warning", warning);
  await settle();

  click(popup() ?? root, "Move to personal");
  await settle();
  await settle();
  emit(env.pty.spawned, env.pty.spawned.length - 1, { state: "idle" });
  await settle();

  expect(env.moves()).toEqual([{ tab: 2, account: 0 }]);
  expect(env.writes).toEqual([PASTED]);
});

test("a meter's 5-hour window at 100% opens the popup for the tab that reported it, once", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  const full = {
    tabs: [],
    meters: [],
    pool: { fiveHour: [], sevenDay: [] },
    warnings: [
      {
        account: 1,
        tab: 2,
        used: 100,
        resetsAt: RESET,
        asOf: SEEN,
        offers: [0],
      },
    ],
  };

  await emitEvent("live", full);
  await settle();
  expect(popup()?.textContent).toContain("Move planner to:");
  expect(popup()?.querySelector(".limit-as-of")?.textContent).toBe(
    `As of ${resetText(Math.floor(SEEN / 1000))}`,
  );
  click(popup() ?? root, "Not now");
  await settle();
  await emitEvent("live", {
    ...full,
    warnings: [{ ...full.warnings[0], used: 100 }],
  });
  await settle();
  await hitLimit(env);

  expect(popup()).toBeNull();
  expect(env.moves()).toEqual([]);
});

test("an offers answer that arrives after the chat left limited opens nothing", async () => {
  const env = limitCore([0]);
  let answer: (offers: number[]) => void = () => undefined;
  const root = await renderApp(() => SAVED, {
    ...env.core,
    live_offers: () =>
      new Promise<number[]>((resolve) => {
        answer = resolve;
      }),
  });
  await open(root, "planner");

  emit(env.pty.spawned, 0, { state: "limited", resetsAt: RESET });
  await settle();
  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  answer([0]);
  await settle();

  expect(popup()).toBeNull();
});

test("the chat going idle after its limit record takes the popup away", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  await hitLimit(env);
  expect(popup()).not.toBeNull();

  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();

  expect(popup()).toBeNull();
});

test("a later live view refreshes the shown popup's offers without opening another", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  const warning = {
    account: 1,
    tab: 2,
    used: 100,
    resetsAt: RESET,
    asOf: SEEN,
    offers: [0],
  };
  await emitEvent("live", {
    tabs: [],
    meters: [],
    pool: { fiveHour: [], sevenDay: [] },
    warnings: [warning],
  });
  await settle();
  expect(popup()?.textContent).toContain("personal");

  await emitEvent("live", {
    tabs: [],
    meters: [],
    pool: { fiveHour: [], sevenDay: [] },
    warnings: [{ ...warning, offers: [] }],
  });
  await settle();

  expect(document.querySelectorAll(".limit-popup")).toHaveLength(1);
  expect(popup()?.textContent).not.toContain("Move to personal");
  expect(popup()?.textContent).toContain("No other signed-in account");
});

test("the popup waits while another dialog is open, so Escape closes only that one", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  await emitEvent("show-shortcuts");
  await settle();
  expect(document.querySelector(".sheet")).not.toBeNull();

  await hitLimit(env);
  expect(popup()).toBeNull();

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  await settle();

  expect(document.querySelectorAll(".sheet")).toHaveLength(1);
  expect(popup()).not.toBeNull();
});

test("removing a project takes its tab's limit popup with it, so popups and shortcuts still work", async () => {
  const env = limitCore([0]);
  const root = await renderApp(() => SAVED, {
    ...env.core,
    tree_load: () => ({
      tree: {
        ...TREE,
        projects: [
          ...TREE.projects,
          { id: 5, name: "beta", folder: String.raw`C:\code\beta` },
        ],
        tabs: [
          ...TREE.tabs,
          { ...TREE.tabs[0], id: 6, projectId: 5, title: "other" },
        ],
        nextId: 7,
      },
      notice: null,
    }),
  });
  await open(root, "planner");
  await hitLimit(env);
  expect(popup()).not.toBeNull();

  click(root, "Remove alpha");
  await settle();
  click(root, "Remove");
  await settle();
  expect(popup()).toBeNull();

  press("/", { ctrlKey: true, shiftKey: true, code: "Slash" });
  await settle();
  expect(root.querySelector('[role="dialog"]')).not.toBeNull();
  press("/", { ctrlKey: true, shiftKey: true, code: "Slash" });
  await settle();

  await open(root, "other");
  await hitLimit(env, 1);
  expect(popup()?.textContent).toContain("Move other to:");
});
