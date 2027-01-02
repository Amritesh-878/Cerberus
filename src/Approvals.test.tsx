import { batch, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, test, vi } from "vitest";

import { Approvals, type TabName } from "./Approvals";
import { ARM_MS } from "./arming";
import { armed, button, click, settle } from "./harness";
import type { Decided, Decision, Landed, PendingMessage } from "./messaging";

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  document.body.innerHTML = "";
});

const NAMES: Partial<Record<number, TabName>> = {
  3: {
    accountId: 0,
    account: "personal",
    color: undefined,
    place: "alpha / planner",
  },
  6: { accountId: 1, account: "work", color: undefined, place: "beta / coder" },
};

const UNKNOWN: TabName = {
  accountId: undefined,
  account: "Default account",
  color: undefined,
  place: "tab ?",
};

const message = (id: number, text: string): PendingMessage => ({
  id,
  from: 3,
  to: 6,
  text,
  antigravity: false,
  toAntigravity: false,
});

function show(
  first: PendingMessage[],
  answer: Decided = { how: "delivered", from: 3, to: 6 },
  instead: Decided | Error = { how: "prefilled", from: 3, to: 6 },
) {
  const decisions: [number, Decision][] = [];
  const approved: [number, number][] = [];
  const typed: number[] = [];
  const dropped: number[] = [];
  const [pending, setPending] = createSignal(first);
  const [senderGone, setSenderGone] = createSignal<number[]>([]);
  let land: (landed: Landed) => void = () => undefined;
  const root = document.createElement("div");
  document.body.append(root);
  // The first message is on screen long enough at once; later ones wait for real.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  dispose = render(
    () => (
      <Approvals
        pending={pending()}
        senderGone={senderGone()}
        onLanded={(hear) => {
          land = hear;
          return () => undefined;
        }}
        name={(tab) => NAMES[tab] ?? UNKNOWN}
        decide={(id, decision) => {
          decisions.push([id, decision]);
          // The core takes the message out of the queue once it is decided.
          setPending((all) => all.filter((m) => m.id !== id));
          return Promise.resolve(answer);
        }}
        typeIn={(id) => {
          typed.push(id);
          return instead instanceof Error
            ? Promise.reject(instead)
            : Promise.resolve(instead);
        }}
        discard={(id) => {
          dropped.push(id);
          return Promise.resolve();
        }}
        onApproved={(from, to) => approved.push([from, to])}
      />
    ),
    root,
  );
  vi.advanceTimersByTime(ARM_MS);
  vi.useRealTimers();
  // One core snapshot carries both, so they change together.
  const senderLeft = (id: number) => {
    batch(() => {
      setSenderGone((all) => [...all, id]);
      setPending((all) => all.filter((m) => m.id !== id));
    });
  };
  return {
    root,
    decisions,
    approved,
    typed,
    dropped,
    setPending,
    senderLeft,
    land: (landed: Landed) => {
      land(landed);
    },
  };
}

function textBox(root: HTMLElement): HTMLTextAreaElement {
  const box = root.querySelector<HTMLTextAreaElement>(".approval-text");
  if (!box) throw new Error("no message box");
  return box;
}

test("the popup shows both tabs and the whole message", () => {
  const { root } = show([message(1, "what is 2+2?\nshow your work")]);

  const lines = [...root.querySelectorAll(".approval-tab")].map(
    (l) => l.textContent,
  );
  expect(lines).toEqual([
    "Frompersonal alpha / planner",
    "Towork beta / coder",
  ]);
  expect(textBox(root).value).toBe("what is 2+2?\nshow your work");
  expect(root.querySelector(".approval-count")).toBeNull();
  // Account 0 keeps its colour too.
  expect(
    root.querySelectorAll(".approval-tab .account-tag[style]"),
  ).toHaveLength(2);
});

test("a message from Gemini says so, and that approving lets it read the answers", async () => {
  const { root, setPending } = show([
    { ...message(1, "is it done?"), antigravity: true },
  ]);

  expect(root.querySelector("h2")?.textContent).toBe("Message from Gemini");
  const from = root.querySelector(".approval-tab");
  // Not an account's colour or name, whatever the tab itself has.
  expect(from?.textContent).toBe("FromAntigravity alpha / planner");
  expect(from?.querySelector(".account-tag[style]")).toBeNull();
  const reads = root.querySelector(".approval-reads")?.textContent;
  expect(reads).toContain("Gemini can read this Claude chat's answers");
  expect(reads).toContain("They go to Google");

  setPending([message(2, "between accounts")]);
  await settle();
  expect(root.querySelector("h2")?.textContent).toBe(
    "Message between accounts",
  );
  expect(root.querySelector(".approval-reads")).toBeNull();
});

test("approve sends the text as it was and shows both chats", async () => {
  const { root, decisions, approved } = show([message(1, "hi")]);

  click(root, "Approve");
  await settle();

  expect(decisions).toEqual([[1, { kind: "approve", text: "hi" }]]);
  expect(approved).toEqual([[3, 6]]);
  expect(root.querySelector(".approval")).toBeNull();
});

test("an edit is sent as edited and the button says so", async () => {
  const { root, decisions } = show([message(1, "a long question")]);
  const box = textBox(root);

  box.value = "shorter";
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  await settle();

  expect(root.querySelector(".approval-edited")?.textContent).toContain(
    "Edited",
  );
  click(root, "Approve edited");
  await settle();
  expect(decisions).toEqual([[1, { kind: "approve", text: "shorter" }]]);
});

test("reject sends nothing on and opens no split", async () => {
  const { root, decisions, approved } = show([message(1, "hi")], {
    how: "rejected",
  });

  click(root, "Reject");
  await settle();

  expect(decisions).toEqual([[1, { kind: "reject" }]]);
  expect(approved).toEqual([]);
});

test("a message whose sending chat is gone says so, then the next shows", async () => {
  const { root, decisions, senderLeft } = show([
    message(1, "hi"),
    message(2, "next"),
  ]);

  senderLeft(1);
  await settle();

  expect(root.querySelector(".approval")?.textContent).toContain(
    "The sending chat closed. Its message was dropped.",
  );
  click(root, "Close");
  await settle();
  expect(textBox(root).value).toBe("next");
  expect(decisions).toEqual([]);
});

test("a gone sender's message behind the shown one leaves quietly", async () => {
  const { root, senderLeft } = show([message(1, "hi"), message(2, "next")]);

  senderLeft(2);
  await settle();

  expect(textBox(root).value).toBe("hi");
  expect(root.querySelector(".approval-count")).toBeNull();
});

test("waiting messages queue in order with a count", async () => {
  const { root } = show([message(1, "first"), message(2, "second")]);

  expect(root.querySelector(".approval-count")?.textContent).toBe("1 of 2");
  click(root, "Reject");
  await settle();

  expect(textBox(root).value).toBe("second");
  expect(root.querySelector(".approval-count")).toBeNull();
});

test("escape and enter in the box never approve", async () => {
  const { root, decisions } = show([message(1, "hi")]);
  const box = textBox(root);

  for (const key of ["Escape", "Enter"]) {
    box.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  }
  await settle();

  expect(decisions).toEqual([]);
  expect(root.querySelector(".approval")).not.toBeNull();
});

test("enter on a focused approve button does not approve", async () => {
  const { root, decisions } = show([message(1, "hi")]);
  const approve = button(root, "Approve");
  approve.focus();

  const enter = new KeyboardEvent("keydown", {
    key: "Enter",
    bubbles: true,
    cancelable: true,
  });
  approve.dispatchEvent(enter);
  await settle();

  expect(enter.defaultPrevented).toBe(true);
  expect(decisions).toEqual([]);
});

test("an empty message cannot be approved", async () => {
  const { root } = show([message(1, "hi")]);
  const box = textBox(root);

  box.value = "  ";
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  await settle();

  expect(button(root, "Approve edited").disabled).toBe(true);
});

test("a typed-in message says it waits for enter until dismissed, then the next shows", async () => {
  const { root } = show([message(1, "hi"), message(2, "next")], {
    how: "prefilled",
    from: 3,
    to: 6,
  });

  click(root, "Approve");
  await settle();

  expect(root.querySelector(".approval")?.textContent).toContain(
    "Typed into work · beta / coder. Press Enter there to send.",
  );
  click(root, "Close");
  await settle();
  expect(textBox(root).value).toBe("next");
});

test("a failed delivery says why", async () => {
  const { root } = show([message(1, "hi")], {
    how: "failed",
    reason: "the target tab is closed",
  });

  click(root, "Approve");
  await settle();

  expect(root.querySelector(".approval")?.textContent).toContain(
    "Not delivered: the target tab is closed",
  );
});

test("an inbox message that hasn't shown is typed in only when asked", async () => {
  const { root, approved, typed } = show([message(1, "hi")], {
    how: "unconfirmed",
    id: 1,
    from: 3,
    to: 6,
  });

  click(root, "Approve");
  await settle();

  expect(approved).toEqual([[3, 6]]);
  expect(typed).toEqual([]);
  expect(root.querySelector(".approval")?.textContent).toContain(
    "In work · beta / coder's inbox but not shown yet.",
  );
  click(root, "Type it in instead");
  await settle();

  expect(typed).toEqual([1]);
  const said = root.querySelector(".approval")?.textContent;
  expect(said).toContain(
    "Typed into work · beta / coder. Press Enter there to send.",
  );
  expect(said).toContain("If the first copy arrives too");
});

const unshown = { how: "unconfirmed", id: 1, from: 3, to: 6 } as const;

test("an unshown message that can't be typed in any more loses its button, not its doubt", async () => {
  const { root, land, dropped } = show([message(1, "hi")], unshown);
  click(root, "Approve");
  await settle();

  land({ id: 1, decided: { how: "tooLate" } });

  expect(root.querySelector(".approval")?.textContent).toContain(
    "Given to work · beta / coder but not shown there. It may have arrived, but it can't be typed in any more.",
  );
  expect(root.textContent).not.toContain("Type it in instead");
  // Whoever follows the message hears that the user is done with it.
  click(root, "Close");
  await settle();
  expect(dropped).toEqual([1]);
  expect(root.querySelector(".approval")).toBeNull();
});

test("a message that is too late before its approval is answered offers no button", async () => {
  const { root, land } = show([message(1, "hi")], unshown);

  click(root, "Approve");
  land({ id: 1, decided: { how: "tooLate" } });
  await settle();

  expect(root.textContent).toContain("can't be typed in any more");
  expect(root.textContent).not.toContain("Type it in instead");
});

test("typing in that is refused says why, and the button stays only while it can be tried again", async () => {
  const refused = new Error("the target tab is closed.");
  refused.toString = () => refused.message;
  const { root, land } = show([message(1, "hi")], unshown, refused);
  click(root, "Approve");
  await settle();

  click(root, "Type it in instead");
  await settle();

  expect(root.querySelector(".error")?.textContent).toBe(
    "The target tab is closed.",
  );
  expect(root.textContent).toContain("Type it in instead");
  land({ id: 1, decided: { how: "tooLate" } });
  expect(root.textContent).not.toContain("Type it in instead");
});

test("one typed in instead that fails says that the first copy may have arrived, and opens no split", async () => {
  const { root, approved } = show([message(1, "hi")], unshown, {
    how: "failed",
    reason: "the target tab is closed.",
  });
  click(root, "Approve");
  await settle();
  const before = [...approved];

  click(root, "Type it in instead");
  await settle();

  expect(root.querySelector(".approval")?.textContent).toContain(
    "closed. The first copy may have arrived.",
  );
  expect(approved).toEqual(before);
});

test("closing an unshown message's notice drops its kept text", async () => {
  const { root, typed, dropped } = show([message(1, "hi")], {
    how: "unconfirmed",
    id: 1,
    from: 3,
    to: 6,
  });

  click(root, "Approve");
  await settle();
  click(root, "Close");
  await settle();

  expect(dropped).toEqual([1]);
  expect(typed).toEqual([]);
  expect(root.querySelector(".approval")).toBeNull();
});

test("another message in the same place waits before a click counts", async () => {
  const { root, decisions, setPending } = show([
    message(1, "harmless"),
    message(2, "not read yet"),
  ]);

  // The sending chat takes the first one back just before the click.
  setPending([message(2, "not read yet")]);
  await settle();
  for (const name of ["Approve", "Reject"]) {
    expect(button(root, name).disabled).toBe(true);
    click(root, name);
  }
  await settle();
  expect(decisions).toEqual([]);
  expect(textBox(root).value).toBe("not read yet");

  await armed();
  click(root, "Approve");
  await settle();
  expect(decisions).toEqual([[2, { kind: "approve", text: "not read yet" }]]);
});

test("a message under a notice waits too once the notice is closed", async () => {
  const { root, decisions, senderLeft } = show([
    message(1, "hi"),
    message(2, "next"),
  ]);
  senderLeft(1);
  await armed();

  click(root, "Close");
  await settle();
  click(root, "Approve");
  await settle();

  expect(textBox(root).value).toBe("next");
  expect(decisions).toEqual([]);
});

test("a message longer than its box says so", async () => {
  const { root } = show([message(1, "short")]);
  const box = textBox(root);
  const note = () => root.querySelector(".note")?.textContent;
  expect(note()).toBeUndefined();

  // happy-dom lays nothing out, so the sizes are given.
  Object.defineProperty(box, "clientHeight", { value: 120 });
  Object.defineProperty(box, "scrollHeight", { value: 900 });
  box.value = "much longer";
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  await settle();

  expect(note()).toContain("longer than this box");
});

test("another message in the queue doesn't hold up the one on screen", async () => {
  const { root, decisions, setPending } = show([message(1, "hi")]);
  expect(button(root, "Approve").disabled).toBe(false);

  setPending([message(1, "hi"), message(2, "later")]);
  await settle();

  expect(root.querySelector(".approval-count")?.textContent).toBe("1 of 2");
  for (const name of ["Approve", "Reject"]) {
    expect(button(root, name).disabled).toBe(false);
  }
  click(root, "Approve");
  await settle();
  expect(decisions).toEqual([[1, { kind: "approve", text: "hi" }]]);
});

const GEMINI = "Antigravity · beta / coder";
const toGemini = { ...message(1, "hi"), toAntigravity: true };
const waiting = (
  why: "step" | "turn" | "tools" | "question" | "draft" | "away",
): Decided => ({
  how: "waiting",
  id: 1,
  from: 3,
  to: 6,
  why,
});

test("a message to Gemini says where its text goes and who presses Enter", () => {
  const { root } = show([toGemini]);

  const said = root.querySelector(".approval")?.textContent ?? "";
  expect(said).toContain("Message to Gemini");
  expect(said).toContain("Antigravity beta / coder");
  expect(said).toContain("goes to Google");
  expect(said).toContain("you press Enter there");
  expect(said).not.toContain("can read this Claude chat");
});

test("a message Gemini gets with its next step needs nothing, and one typed in later asks for Enter", async () => {
  const { root, approved, land } = show([toGemini], waiting("step"));

  click(root, "Approve");
  await settle();
  expect(approved).toEqual([[3, 6]]);
  expect(root.querySelector(".approval")).toBeNull();

  land({ id: 1, decided: { how: "prefilled", from: 3, to: 6 } });
  expect(root.querySelector(".approval")?.textContent).toContain(
    `Typed into ${GEMINI}. Press Enter there to send.`,
  );
});

test("a question holds a message back until it lands", async () => {
  const { root, land } = show([toGemini], waiting("question"));

  click(root, "Approve");
  await settle();
  expect(root.querySelector(".approval")?.textContent).toContain(
    `Waits until you answer the question in ${GEMINI}.`,
  );

  land({ id: 1, decided: { how: "delivered", from: 3, to: 6 } });
  expect(root.querySelector(".approval")).toBeNull();
});

test.each([
  [
    "draft",
    `Waits until you send or clear the text in the prompt of ${GEMINI}.`,
  ],
  ["away", `Waits until the prompt of ${GEMINI} is on screen again.`],
] as const)(
  "a prompt that isn't free (%s) holds a message back",
  async (why, said) => {
    const { root } = show([toGemini], waiting(why));

    click(root, "Approve");
    await settle();

    expect(root.querySelector(".approval")?.textContent).toContain(said);
    expect(root.textContent).not.toContain("Type it in");
  },
);

test("a message that ended before its approval was answered says only how", async () => {
  const { root, land } = show([toGemini], waiting("draft"));

  click(root, "Approve");
  land({ id: 1, decided: { how: "failed", reason: "the target tab closed" } });
  await settle();
  const said = root.querySelector(".approval")?.textContent;
  expect(said).toContain("Not delivered: the target tab closed");
});

test("a message that waits for something else now says so, and only while it does", async () => {
  const { root, land } = show([toGemini], waiting("step"));
  const said = () => root.querySelector(".approval")?.textContent;

  click(root, "Approve");
  await settle();
  expect(said()).toBeUndefined();

  land({ id: 1, decided: waiting("question") });
  expect(said()).toContain("Waits until you answer the question");
  land({ id: 1, decided: waiting("draft") });
  expect(said()).toContain("Waits until you send or clear the text");
  expect(root.querySelectorAll(".approval")).toHaveLength(1);
  land({ id: 1, decided: waiting("step") });
  expect(said()).toBeUndefined();

  land({ id: 1, decided: waiting("away") });
  click(root, "Close");
  await settle();
  land({ id: 1, decided: { how: "prefilled", from: 3, to: 6 } });
  expect(said()).toContain(`Typed into ${GEMINI}.`);
});

test("a message to Gemini that is typed in instead can wait for its prompt", async () => {
  const { root, typed, land } = show([toGemini], unshown, waiting("turn"));
  const said = () => root.querySelector(".approval")?.textContent;
  click(root, "Approve");
  await settle();

  click(root, "Type it in instead");
  await settle();

  expect(typed).toEqual([1]);
  expect(said()).toContain(
    `Will be typed into ${GEMINI} once Gemini has finished.`,
  );
  expect(root.textContent).not.toContain("Type it in instead");
  land({ id: 1, decided: { how: "prefilled", from: 3, to: 6 } });
  expect(said()).toContain("Press Enter there to send. If the first copy");
});
