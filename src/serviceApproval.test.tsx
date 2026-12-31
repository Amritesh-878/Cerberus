import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test, vi } from "vitest";

import {
  armed,
  button,
  cleanup,
  click,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import type { BridgeSnapshot, PendingMessage, ServiceAsk } from "./messaging";
import { BY_SHOWN_MS, type Draft } from "./services";

afterEach(async () => {
  vi.useRealTimers();
  await cleanup();
});

const DRAFT: Draft = {
  name: "dev server",
  command: "npm run dev -- --port 5180",
  folder: String.raw`C:\work\site`,
  shell: null,
  startWithApp: false,
  restart: true,
};

const ask = (id: number, change: Partial<Draft> = {}): ServiceAsk => ({
  id,
  tab: 3,
  antigravity: false,
  draft: { ...DRAFT, ...change },
  busy: false,
});

const message: PendingMessage = {
  id: 1,
  from: 3,
  to: 6,
  text: "hi there",
  antigravity: false,
  toAntigravity: false,
};

const waiting = (
  services: ServiceAsk[],
  pending: PendingMessage[] = [],
): BridgeSnapshot => ({ pending, notes: [], senderGone: [], services });

async function show(
  first: BridgeSnapshot,
  answer: () => unknown = () => null,
): Promise<{
  root: HTMLElement;
  verdicts: unknown[];
  decided: unknown[];
  now: (snapshot: BridgeSnapshot) => Promise<void>;
}> {
  const verdicts: unknown[] = [];
  const decided: unknown[] = [];
  const root = await renderApp(() => SAVED, {
    bridge_snapshot: () => first,
    bridge_decide_service: (args) => {
      verdicts.push(args);
      return answer();
    },
    bridge_decide: (args) => {
      decided.push(args);
      return { how: "rejected" };
    },
  });
  await settle();
  const now = async (snapshot: BridgeSnapshot) => {
    await emitEvent("bridge", snapshot);
    await settle();
  };
  return { root, verdicts, decided, now };
}

const popup = (root: HTMLElement) =>
  root.querySelector<HTMLElement>(".service-approval");

function box(root: HTMLElement, label: string): HTMLInputElement {
  const found = [...(popup(root)?.querySelectorAll("label") ?? [])].find(
    (l) => l.querySelector("span")?.textContent === label,
  );
  const input = found?.querySelector<HTMLInputElement>(
    "input, textarea, select",
  );
  if (!input) throw new Error(`no ${label} box`);
  return input;
}

function type(input: HTMLInputElement, text: string): void {
  input.value = text;
  input.dispatchEvent(new InputEvent("input", { bubbles: true }));
}

test("the popup names the tab and shows the whole command, folder and shell", async () => {
  const command = `npm run dev ${"--flag=value ".repeat(60)}&& last-part`;
  const { root } = await show(waiting([ask(1, { command })]));

  const shown = popup(root);
  expect(shown?.querySelector(".approval-tab")?.textContent).toContain("From");
  expect(box(root, "Name").value).toBe("dev server");
  expect(box(root, "Command").tagName).toBe("TEXTAREA");
  expect(box(root, "Command").value).toBe(command);
  expect(shown?.querySelector(".env-name")?.textContent).toBe(DRAFT.folder);
  expect(box(root, "Shell").textContent).toContain(
    "The Shell setting's, PowerShell",
  );
  expect(box(root, "Start with Cerberus").checked).toBe(false);
  expect(box(root, "Restart if it stops").checked).toBe(true);
});

test("it takes no focus, and neither Enter nor Escape decides", async () => {
  const { root, verdicts } = await show(waiting([ask(1)]));
  await armed();
  expect(popup(root)?.contains(document.activeElement)).toBe(false);

  const approve = button(root, "Approve");
  for (const key of ["Enter", "Escape"]) {
    for (const target of [box(root, "Name"), box(root, "Command"), window]) {
      target.dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true }),
      );
    }
  }
  approve.focus();
  const enter = new KeyboardEvent("keydown", {
    key: "Enter",
    bubbles: true,
    cancelable: true,
  });
  approve.dispatchEvent(enter);
  await settle();

  expect(enter.defaultPrevented).toBe(true);
  expect(verdicts).toEqual([]);
  expect(popup(root)).not.toBeNull();
});

test("Approve sends what the popup holds, with the user's changes", async () => {
  const { root, verdicts } = await show(waiting([ask(4)]));
  await armed();

  type(box(root, "Name"), "site");
  type(box(root, "Command"), "npm run dev");
  await settle();
  click(root, "Approve edited");
  await settle();

  expect(verdicts).toEqual([
    {
      id: 4,
      verdict: {
        kind: "approve",
        draft: { ...DRAFT, name: "site", command: "npm run dev" },
      },
    },
  ]);
});

test("Reject says no, and a click right after it opened decides nothing", async () => {
  const { root, verdicts } = await show(waiting([ask(4)]));

  for (const name of ["Approve", "Reject"]) {
    expect(button(root, name).disabled).toBe(true);
    click(root, name);
  }
  await settle();
  expect(verdicts).toEqual([]);
  await armed();
  click(root, "Reject");
  await settle();

  expect(verdicts).toEqual([{ id: 4, verdict: { kind: "reject" } }]);
});

test("a service that can't be added stays, says why and keeps the edits", async () => {
  const { root, now } = await show(waiting([ask(1)]), () =>
    // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- the core's errors are strings
    Promise.reject("another service is named site"),
  );
  await armed();
  type(box(root, "Name"), "site");
  await settle();

  click(root, "Approve edited");
  await settle();
  await now(waiting([ask(1)]));

  expect(popup(root)?.querySelector(".error")?.textContent).toBe(
    "another service is named site",
  );
  expect(box(root, "Name").value).toBe("site");
});

test("edits outlive another change of the bridge while the approval is saved", async () => {
  let refuse: (why: string) => void = () => undefined;
  const { root, verdicts, now } = await show(
    waiting([ask(1)]),
    () =>
      new Promise((_, reject) => {
        refuse = reject;
      }),
  );
  await armed();
  type(box(root, "Name"), "site");
  await settle();
  click(root, "Approve edited");

  await now(waiting([{ ...ask(1), busy: true }], [message]));
  expect(box(root, "Name").value).toBe("site");
  expect(button(root, "Reject").disabled).toBe(true);
  refuse("services not saved: disk full");
  await settle();
  // Still being saved by the core's own word, so nothing can be pressed twice.
  expect(button(root, "Approve edited").disabled).toBe(true);
  await now(waiting([ask(1)], [message]));

  expect(popup(root)?.querySelector(".error")?.textContent).toContain(
    "disk full",
  );
  expect(box(root, "Name").value).toBe("site");
  expect(button(root, "Approve edited").disabled).toBe(false);
  expect(verdicts).toHaveLength(1);
});

test("a cancelled request goes, and the next one starts fresh", async () => {
  const { root, now } = await show(
    waiting([ask(1), ask(2, { name: "tunnel" })]),
  );
  expect(popup(root)?.querySelector(".approval-count")?.textContent).toBe(
    "1 of 2",
  );
  type(box(root, "Name"), "half typed");

  await now(waiting([ask(2, { name: "tunnel" })]));
  expect(box(root, "Name").value).toBe("tunnel");
  expect(button(root, "Approve").disabled).toBe(true);

  await now(waiting([]));
  expect(popup(root)).toBeNull();
});

test("a message shows first, then the service, and one that came later waits", async () => {
  const { root, now } = await show(waiting([ask(1)], [message]));
  const text = () =>
    root.querySelector<HTMLTextAreaElement>(".approval-text")?.value;
  expect(root.querySelectorAll(".approval")).toHaveLength(1);
  expect(text()).toBe("hi there");

  await now(waiting([ask(1)]));
  expect(popup(root)).not.toBeNull();
  type(box(root, "Name"), "half typed");
  await now(waiting([ask(1)], [{ ...message, id: 2 }]));

  expect(root.querySelectorAll(".approval")).toHaveLength(1);
  expect(box(root, "Name").value).toBe("half typed");
  await now(waiting([], [{ ...message, id: 2 }]));
  expect(popup(root)).toBeNull();
  expect(text()).toBe("hi there");
});

test("a click meant for a message never decides the service after it, nor the other way round", async () => {
  const { root, verdicts, decided, now } = await show(
    waiting([ask(1)], [message]),
  );
  await armed();

  await now(waiting([ask(1)]));
  click(root, "Approve");
  click(root, "Reject");
  await settle();
  expect(popup(root)).not.toBeNull();
  await armed();
  await now(waiting([], [{ ...message, id: 2 }]));
  click(root, "Approve");
  click(root, "Reject");
  await settle();

  expect(popup(root)).toBeNull();
  expect([...verdicts, ...decided]).toEqual([]);
});

test("the row says which chat started it, for a while", async () => {
  const row = {
    id: 0,
    name: "site",
    phase: "running",
    url: null,
    folder: null,
    shell: null,
    startWithApp: false,
    restart: true,
    problem: null,
  };
  const root = await renderApp(() => SAVED, {
    services_view: () => ({ folded: false, services: [row] }),
  });
  await settle();
  const said = () => root.querySelector(".service-by")?.textContent;
  vi.useFakeTimers();

  await emitEvent("service-by", {
    service: 0,
    did: "started",
    by: "work · a / b",
  });
  await vi.advanceTimersByTimeAsync(BY_SHOWN_MS - 1000);
  expect(said()).toBe("Started by work · a / b");
  await emitEvent("service-by", {
    service: 0,
    did: "stopped",
    by: "work · a / b",
  });
  await vi.advanceTimersByTimeAsync(2000);
  expect(said()).toBe("Stopped by work · a / b");
  await vi.advanceTimersByTimeAsync(BY_SHOWN_MS);
  expect(said()).toBeUndefined();
});
