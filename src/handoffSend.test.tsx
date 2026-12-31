import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import {
  HANDOFF,
  handoffCore,
  line,
  LINE,
  PASTED,
  savedHandoff,
  tree,
} from "./handoffHarness";
import {
  armed,
  cleanup,
  click,
  emit,
  open,
  renderApp,
  row,
  SAVED,
  settle,
} from "./harness";
import type { Decided, PendingMessage } from "./messaging";
import type { SavedTab, SavedTree } from "./saved";

afterEach(cleanup);

const CODER = "TASK-026 · Handoff back";
const READY = "TASK-026 · handoff ready · Send";
const WAITING = "TASK-026 · waiting for the planner";
const SENT = "TASK-026 · handoff sent";
const ASKS = "TASK-026 · waiting for approval";
const TYPED = {
  chat: "started",
  cwd: String.raw`C:\code\alpha`,
  wrapped: true,
  cli: "claude",
};

type Env = ReturnType<typeof handoffCore>;

/** The usual tree with the planner changed, and a second coder tab when asked for. */
function planner(change: Partial<SavedTab>, second?: string): SavedTree {
  const saved = tree();
  const tabs = saved.tabs.map((t) => (t.id === 3 ? { ...t, ...change } : t));
  const coder = tabs.find((t) => t.id === 4);
  if (second !== undefined && coder?.handoff)
    tabs.push({
      ...coder,
      id: 5,
      title: "second",
      handoff: { ...coder.handoff, taskId: "TASK-027", file: second },
    });
  return { ...saved, tabs, nextId: 6 };
}

async function send(root: HTMLElement, title = CODER): Promise<void> {
  await open(root, title);
  await settle();
  click(root, "Handoff ready · Send to planner");
  await settle();
  await settle();
}

const alertText = (root: HTMLElement) =>
  root.querySelector(".tab-alert")?.textContent;

async function menu(root: HTMLElement): Promise<HTMLElement> {
  row(root, CODER).dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
  return root.querySelector<HTMLElement>(".tab-menu") ?? root;
}

/** A planner that asks something, with the handoff sent meanwhile. */
async function waiting(env: Env): Promise<HTMLElement> {
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "working" }, { state: "asking" });
  await send(root);
  expect(line(root)).toBe(WAITING);
  return root;
}

async function bridge(
  pending: PendingMessage[],
  senderGone: number[] = [],
): Promise<void> {
  await emitEvent("bridge", { pending, notes: [], senderGone, services: [] });
  await settle();
}

const OFFER: PendingMessage = {
  id: 1,
  from: 4,
  to: 3,
  text: LINE,
  antigravity: false,
  toAntigravity: false,
};

/** A handoff in the approval popup, for a planner on another account. */
async function offered(env: Env): Promise<HTMLElement> {
  const root = await renderApp(() => SAVED, env.core);
  await send(root);
  await bridge([OFFER]);
  expect(line(root)).toBe(ASKS);
  return root;
}

const otherAccount = (decided?: Decided | Error) =>
  handoffCore({
    tree: tree({ plannerAccount: 0 }),
    written: [true],
    ...(decided ? { decided } : {}),
  });

test("a handoff says it waits, and is saved as ready, until its line is typed", async () => {
  const env = handoffCore({ written: [true] });
  const root = await waiting(env);
  expect(env.writes).toEqual([]);
  expect(savedHandoff(env)?.state).toBe("ready");
  expect(root.querySelector(".handoff-ready")).toBeNull();

  emit(env.pty.spawned, 0, { state: "working" }, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([{ id: 1, data: PASTED }]);
  expect(line(root)).toBe(SENT);
  expect(savedHandoff(env)?.state).toBe("sent");
});

test("a handoff sent again is ready on disk while it waits", async () => {
  const saved = tree();
  const coder = saved.tabs.find((t) => t.id === 4);
  if (coder?.handoff) coder.handoff.state = "sent";
  const env = handoffCore({ tree: saved });
  const root = await renderApp(() => SAVED, env.core);
  await open(root, CODER);
  expect(line(root)).toBe(SENT);

  click(await menu(root), "Send to planner again");
  await settle();
  await settle();
  expect(line(root)).toBe(WAITING);
  expect(savedHandoff(env)?.state).toBe("ready");
});

test("a waiting handoff is ready again after a restart", async () => {
  const env = handoffCore({ written: [true] });
  await waiting(env);
  const saved = env.saves.at(-1);
  await cleanup();

  const after = handoffCore(saved ? { tree: saved } : {});
  const root = await renderApp(() => SAVED, after.core);
  expect(line(root)).toBe(READY);
});

test("a waiting handoff can be taken back, and is then never typed", async () => {
  const env = handoffCore({ written: [true] });
  const root = await waiting(env);

  click(await menu(root), "Stop waiting for the planner");
  await settle();
  expect(line(root)).toBe(READY);

  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([]);
});

test.each([
  { how: "delivered", from: 4, to: 3 },
  { how: "prefilled", from: 4, to: 3 },
] as const)("an approved handoff is sent once it is $how", async (decided) => {
  const env = otherAccount(decided);
  const root = await offered(env);
  expect(savedHandoff(env)?.state).toBe("ready");

  await armed();
  click(root, "Approve");
  // The core takes it out of the popup before it is delivered.
  await bridge([]);
  await settle();
  expect(line(root)).toBe(SENT);
  expect(savedHandoff(env)?.state).toBe("sent");
});

test.each([
  { name: "rejected", button: "Reject", decided: { how: "rejected" } },
  {
    name: "that fails",
    button: "Approve",
    decided: { how: "failed", reason: "the target tab is closed" },
  },
] as const)(
  "an offered handoff $name is ready to send again",
  async ({ button, decided }) => {
    const env = otherAccount(decided);
    const root = await offered(env);

    await armed();
    click(root, button);
    await bridge([]);
    await settle();
    expect(line(root)).toBe(READY);
    expect(savedHandoff(env)?.state).toBe("ready");
  },
);

test("an approval the core refuses leaves the handoff in the popup", async () => {
  const env = otherAccount(new Error("Answer the chat's question first"));
  const root = await offered(env);

  await armed();
  click(root, "Approve");
  await settle();
  expect(line(root)).toBe(ASKS);
});

test.each([
  { button: "Type it in instead", after: SENT },
  { button: "Close", after: READY },
])(
  "a handoff not seen in the planner's inbox waits, and $button settles it",
  async ({ button, after }) => {
    const env = otherAccount({ how: "unconfirmed", id: 1, from: 4, to: 3 });
    const root = await offered(env);
    await armed();
    click(root, "Approve");
    await bridge([]);
    await settle();
    expect(line(root)).toBe(WAITING);

    click(root, button);
    await settle();
    expect(line(root)).toBe(after);
  },
);

test("an offer that goes with the planner's chat is ready again, and the coder says why", async () => {
  const env = otherAccount();
  const root = await offered(env);

  await bridge([]);
  expect(line(root)).toBe(READY);
  expect(alertText(root)).toContain("closed before you approved it");
});

test("a planner that closes gives the handoff back, and the coder says why", async () => {
  const env = handoffCore({ written: [true] });
  const root = await waiting(env);

  row(root, "planner")
    .querySelector<HTMLButtonElement>('[aria-label^="Close"]')
    ?.click();
  await settle();
  await settle();
  for (const b of document.querySelectorAll<HTMLButtonElement>("button"))
    if (b.textContent.trim() === "Close") b.click();
  await settle();
  await settle();
  expect(line(root)).toBe("TASK-026 · handoff ready");
  expect(savedHandoff(env)?.state).toBe("ready");
  await open(root, CODER);
  expect(alertText(root)).toContain("The planner tab closed first");
});

test("a line for a typed chat that ends unsaved is never typed into the next one", async () => {
  const env = handoffCore({
    tree: planner({ program: "powershell", title: "shell" }),
    written: [true],
  });
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "shell");
  emit(env.pty.spawned, 0, TYPED);
  await send(root);
  expect(line(root)).toBe(WAITING);

  emit(env.pty.spawned, 0, { chat: "ended", saved: false });
  await settle();
  expect(line(root)).toBe("TASK-026 · handoff ready");
  expect(alertText(root)).toContain("The planner's chat ended first");

  emit(env.pty.spawned, 0, TYPED, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([]);
  expect(line(root)).toBe(READY);

  await send(root);
  expect(env.writes).toEqual([{ id: 1, data: PASTED }]);
  expect(line(root)).toBe(SENT);
  expect(alertText(root)).toBeUndefined();
});

test("a line for a planner's ended chat is not typed into one started in its shell", async () => {
  const env = handoffCore({ written: [true] });
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  emit(env.pty.spawned, 0, { state: "idle" }, { exitCode: 0, ended: true });
  await settle();
  await send(root);
  expect(line(root)).toBe(WAITING);

  emit(env.pty.spawned, env.pty.spawned.length - 2, TYPED, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([]);
  expect(line(root)).toBe(READY);
  expect(alertText(root)).toContain("on another chat now");
});

test("a line sent before the planner's chat turned out to be gone is not typed into its new one", async () => {
  const env = handoffCore({ written: [true] });
  const spawn = env.core.pty_spawn;
  const root = await renderApp(() => SAVED, {
    ...env.core,
    pty_spawn: (args) => ({ ...spawn(args), resume: "missing" }),
  });
  await send(root);
  emit(env.pty.spawned, env.pty.spawned.length - 1, { state: "idle" });
  await settle();

  expect(env.writes).toEqual([]);
  expect(line(root)).toBe(READY);
});

test("a planner on a too old Antigravity CLI gives the handoff back and says to update", async () => {
  const env = handoffCore({
    tree: planner({ program: "agy", account: null }),
    written: [true],
    agyUpdate: "agy update",
  });
  const root = await renderApp(() => SAVED, env.core);
  await send(root);
  await settle();

  expect(env.writes).toEqual([]);
  expect(line(root)).toBe(READY);
  expect(alertText(root)).toContain("too old to say when it is free");
});

test("a planner on a too slow Antigravity CLI gives the handoff back until it is started again", async () => {
  const env = handoffCore({
    tree: planner({ program: "agy", account: null }),
    written: [true],
  });
  const root = await renderApp(() => SAVED, env.core);
  await open(root, "planner");
  await send(root);
  expect(line(root)).toBe(WAITING);

  emit(env.pty.spawned, 0, { agy: "slow" });
  await settle();
  expect(line(root)).toBe(READY);
  expect(alertText(root)).toContain("too slow to say when the planner is free");

  // It still can't be followed, so a second try doesn't wait either.
  await send(root);
  expect(line(root)).toBe(READY);
  expect(env.writes).toEqual([]);
});

test("two waiting handoffs are typed in the order sent, each on its own line, and both are sent", async () => {
  const other = String.raw`C:\plans\completed\task-027.md`;
  const env = handoffCore({ tree: planner({}, other), written: [true] });
  const root = await waiting(env);
  // A working Claude chat takes a line at once, but not ahead of the one that waits.
  emit(env.pty.spawned, 0, { state: "working" });
  await send(root, "second");
  expect(env.writes).toEqual([]);

  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  const second = LINE.replace("TASK-026", "TASK-027").replace(HANDOFF, other);
  expect(env.writes).toEqual([
    { id: 1, data: `\x1b[200~${LINE}\n${second}\x1b[201~` },
  ]);
  expect(env.saves.at(-1)?.tabs.map((t) => t.handoff?.state)).toEqual([
    undefined,
    "sent",
    "sent",
  ]);
});

test("a coder tab that closes after Send still gets its line to the planner", async () => {
  const env = handoffCore({ written: [true] });
  const root = await waiting(env);
  click(root, `Close ${CODER}`);
  await settle();
  await settle();

  emit(env.pty.spawned, 0, { state: "idle" });
  await settle();
  expect(env.writes).toEqual([{ id: 1, data: PASTED }]);
});
