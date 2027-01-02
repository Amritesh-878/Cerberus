import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { createAgyAddDirs } from "./agyAddDir";
import { claim, release } from "./agyClaims";
import type { LiveState } from "./board";
import { createChatInputs } from "./chatInput";
import type { TabAlert } from "./tabsState";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

const TAB = 3;
const A = String.raw`C:\code\plans`;
const B = String.raw`C:\code\more`;
const add = (folder: string) => `/add-dir ${folder}`;
const paste = (folder: string) => `\x1b[200~${add(folder)}\x1b[201~`;
const typed = (folder: string) => [paste(folder), "\x1b", "\r"];
const ENTER = "\r";

/** An idle chat whose input shows a paste at once and sends it on Enter, unless `stalled`. */
function chat() {
  const inputs = createChatInputs();
  const writes: string[] = [];
  let [quietSince, enteredAt] = [-Infinity, -Infinity];
  const its = {
    input: "" as string | undefined,
    stalled: false,
    run: 1,
    running: true,
    folders: [A, B],
    alert: undefined as TabAlert | undefined,
  };
  inputs.bindSender(TAB, {
    empty: () => true,
    filled: () => undefined,
    coreTypes: () => undefined,
    coreTyped: () => undefined,
    send: () => undefined,
    written: () => Promise.resolve(),
    quiet: () => Date.now() - quietSince,
    entered: () => enteredAt,
    input: () => its.input,
    screen: () => ({ rows: [], cursor: 0 }),
    endsWith: () => false,
    keys: (keys) => {
      writes.push(keys);
      if (its.stalled) return;
      if (keys === ENTER) its.input = "";
      else if (keys !== "\x1b") its.input = keys.slice(6, -6);
    },
  });
  const says = (state: LiveState["state"]) => {
    inputs.lastState.set(TAB, state);
  };
  says("idle");
  const queue = createAgyAddDirs({
    inputs,
    setAlert: (_, alert) => {
      its.alert = alert;
    },
    alertOf: () => its.alert,
    runOf: () => its.run,
    isRunning: () => its.running,
    hasFolder: (_, folder) => its.folders.includes(folder),
  });
  /** A key of the user's, and what the input holds after it. */
  const user = (after: string | undefined, enter = false) => {
    quietSince = Date.now();
    if (enter) enteredAt = Date.now();
    its.input = after;
  };
  const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);
  const note = () => its.alert?.text ?? "";
  const sender = () => {
    const bound = inputs.senders.get(TAB);
    if (!bound) throw new Error("no sender");
    return bound;
  };
  return { ...queue, its, writes, says, user, pass, note, sender };
}

test("a command left to the user counts as handled once they send it", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(100);
  agy.user(add(A));
  await agy.pass(5_000);
  expect(agy.note()).toBe(
    `${add(A)} is in the chat's input. Press Esc, then Enter to add it, or clear it.`,
  );

  agy.user("", true);
  await agy.pass(10_000);

  expect(agy.note()).toBe(`Added ${A} to the chat`);
  expect(agy.writes).toEqual([paste(A)]);
});

test("one the user sends while Antigravity is slow is still handled", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(100);
  agy.user(add(A), true);
  await agy.pass(4_000);
  agy.its.input = "";
  await agy.pass(10_000);

  expect(agy.note()).toBe(`Added ${A} to the chat`);
  expect(agy.writes).toEqual([paste(A)]);
});

test("one the user clears is not typed again, and is not said to be added", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(450);
  expect(agy.writes).toEqual([paste(A), "\x1b"]);
  agy.user(add(A));
  await agy.pass(100);
  expect(agy.note()).toContain("Press Esc, then Enter to add it");

  agy.user("");
  await agy.pass(10_000);

  expect(agy.note()).toContain("isn't in the running chat");
  expect(agy.writes).toHaveLength(2);
});

test("an Enter that only picks the same folder from Antigravity's list is not the one that sends", async () => {
  const picks = async () => {
    const agy = chat();
    agy.add(TAB, A);
    await agy.pass(100);
    agy.user(`${add(A)}\\`, true);
    await agy.pass(1_000);
    expect(agy.note()).toContain("Press Esc, then Enter to add it");
    return agy;
  };
  const sent = await picks();
  sent.user("", true);
  await sent.pass(10_000);
  expect(sent.note()).toBe(`Added ${A} to the chat`);
  expect(sent.writes).toEqual([paste(A)]);

  const cleared = await picks();
  cleared.user("");
  await cleared.pass(10_000);
  expect(cleared.note()).toContain("isn't in the running chat");
  expect(cleared.writes).toEqual([paste(A)]);
});

test("a command the user changed is a draft, and the folder goes in after it", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(100);
  agy.user(`${add(A)}h`);
  await agy.pass(1_000);
  expect(agy.note()).toContain("There's text in the chat's input");

  agy.user("", true);
  await agy.pass(10_000);

  expect(agy.writes).toEqual([paste(A), ...typed(A)]);
  expect(agy.note()).toBe(`Added ${A} to the chat`);
});

test("an input that empties late after Enter gets the command once", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(500);
  agy.its.stalled = true;
  await agy.pass(10_000);
  expect(agy.writes).toEqual(typed(A));
  expect(agy.note()).toContain(`Antigravity hasn't taken ${add(A)} yet`);

  agy.its.input = "";
  await agy.pass(1_000);

  expect(agy.note()).toBe(`Added ${A} to the chat`);
  expect(agy.writes).toEqual(typed(A));
});

test("a stalled chat gets one paste, which is finished once it shows", async () => {
  const agy = chat();
  agy.its.stalled = true;
  agy.add(TAB, A);
  await agy.pass(20_000);
  expect(agy.writes).toEqual([paste(A)]);
  expect(agy.note()).toContain(`Antigravity hasn't shown ${add(A)} yet`);

  agy.its.stalled = false;
  agy.its.input = add(A);
  await agy.pass(1_000);

  expect(agy.writes).toEqual(typed(A));
  expect(agy.note()).toBe(`Added ${A} to the chat`);
});

test("a paste that never showed is not repeated once the user types on", async () => {
  const agy = chat();
  agy.its.stalled = true;
  agy.add(TAB, A);
  await agy.pass(5_000);
  agy.user("", true);
  await agy.pass(1_000);
  expect(agy.note()).toContain("If it turns up in the input, send or clear it");

  agy.user("next question");
  await agy.pass(500);
  expect(agy.note()).toContain(`can't tell if ${A} went into the chat`);
  agy.user("", true);
  await agy.pass(10_000);
  expect(agy.writes).toEqual([paste(A)]);
});

test("a command Antigravity dropped by itself is typed once more, not for ever", async () => {
  const agy = chat();
  agy.its.stalled = true;
  agy.add(TAB, A);
  for (let i = 0; i < 5; i++) {
    agy.its.input = add(A);
    await agy.pass(200);
    agy.its.input = "";
    await agy.pass(200);
  }

  expect(agy.writes).toEqual([paste(A), paste(A)]);
  expect(agy.note()).toContain("isn't in the running chat");
});

test("a redraw that shows the input empty for a moment is no answer", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(100);
  agy.user("");
  await agy.pass(60);
  agy.its.input = add(A);
  await agy.pass(1_000);

  expect(agy.note()).toContain("Enter to add it, or clear it");
});

test("nothing is typed until two seconds after the last key, also with an empty input", async () => {
  const agy = chat();
  agy.user("");
  agy.add(TAB, A);
  await agy.pass(1_900);
  expect(agy.writes).toEqual([]);

  await agy.pass(2_000);
  expect(agy.writes).toEqual(typed(A));
});

test("two folders go in one after the other", async () => {
  const agy = chat();
  agy.says("working");
  agy.add(TAB, A);
  agy.add(TAB, B);
  agy.add(TAB, A);
  await agy.pass(1_500);
  agy.says("idle");
  await agy.pass(10_000);

  expect(agy.writes).toEqual([...typed(A), ...typed(B)]);
  expect(agy.note()).toBe(`Added ${B} to the chat`);
});

test("a note follows what is true: the question answered, the folder removed", async () => {
  const agy = chat();
  agy.says("asking");
  agy.add(TAB, A);
  expect(agy.note()).toContain("Antigravity is asking you something");

  agy.says("working");
  await agy.pass(1_000);
  expect(agy.note()).toContain("Gemini is still working");

  agy.its.folders = [];
  await agy.pass(1_000);
  expect(agy.note()).toBe("");
  agy.says("idle");
  await agy.pass(5_000);
  expect(agy.writes).toEqual([]);
});

test("a folder removed with its command in the input is never entered", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(100);
  agy.its.folders = [];
  await agy.pass(5_000);
  expect(agy.writes).toEqual([paste(A)]);
  expect(agy.note()).toContain(`Clear ${add(A)} from the chat's input`);

  agy.user("");
  await agy.pass(1_000);
  expect(agy.note()).toBe("");
});

test("a program that exits or restarts ends the wait and its note, also in the middle of typing", async () => {
  const gone = chat();
  gone.says("working");
  gone.add(TAB, A);
  expect(gone.note()).toContain("still working");
  gone.its.running = false;
  await gone.pass(1_000);
  expect(gone.note()).toBe("");

  const again = chat();
  again.add(TAB, A);
  await again.pass(100);
  again.its.run = 2;
  await again.pass(10_000);
  expect(again.writes).toEqual([paste(A)]);
  expect(again.note()).toBe("");
});

test("another part's note is never replaced or cleared, and a dismissed one stays away", async () => {
  const agy = chat();
  const other = { text: "That chat is already open." };
  agy.says("working");
  agy.its.alert = other;
  agy.add(TAB, A);
  await agy.pass(3_000);
  expect(agy.its.alert).toBe(other);

  agy.its.alert = undefined;
  await agy.pass(1_000);
  expect(agy.note()).toContain("still working");
  agy.its.alert = undefined;
  await agy.pass(3_000);
  expect(agy.note(), "dismissed").toBe("");

  agy.its.alert = other;
  agy.its.running = false;
  await agy.pass(3_000);
  expect(agy.its.alert).toBe(other);
});

test("a second folder's wait can take the place of the first one's result", async () => {
  const agy = chat();
  agy.add(TAB, A);
  await agy.pass(3_000);
  expect(agy.note()).toBe(`Added ${A} to the chat`);

  agy.says("working");
  agy.add(TAB, B);
  expect(agy.note()).toContain("still working");
});

test("a folder waits while a message is being typed, and no message comes while a folder is", async () => {
  const agy = chat();
  const sender = agy.sender();
  // The core has heard that the prompt is empty, and what it types isn't drawn yet.
  expect(claim(sender, "message", 5_000)).toBe(true);
  agy.add(TAB, A);
  await agy.pass(3_000);
  expect(agy.writes).toEqual([]);

  agy.its.stalled = true;
  release(sender, "message");
  await agy.pass(1_500);
  expect(agy.writes).toEqual([paste(A)]);
  expect(claim(sender, "message", 5_000)).toBe(false);

  agy.its.stalled = false;
  agy.its.input = add(A);
  await agy.pass(1_500);
  expect(agy.writes).toEqual(typed(A));
  expect(claim(sender, "message", 5_000)).toBe(true);
});

test("a message that never came holds a folder up only for a while", async () => {
  const agy = chat();
  claim(agy.sender(), "message", 5_000);
  agy.add(TAB, A);
  await agy.pass(8_000);
  expect(agy.writes).toEqual(typed(A));
});
