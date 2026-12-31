import { Terminal } from "@xterm/xterm";
import { createRoot } from "solid-js";
import { afterEach, expect, test, vi } from "vitest";

import { claim } from "./agyClaims";
import { answerAgyLooks, endsAtCursor } from "./agyPrompt";
import type { Sender } from "./Terminal";

const core = vi.hoisted(() => ({
  look: undefined as ((event: { payload: unknown }) => void) | undefined,
  answers: [] as unknown[],
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (_: string, hear: (event: { payload: unknown }) => void) => {
    core.look = hear;
    return Promise.resolve(() => undefined);
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (_: string, args: unknown) => {
    core.answers.push(args);
    return Promise.resolve();
  },
}));

const HEAD =
  '[Cerberus: a message from tab "4" (Claude · shop / planner), approved by the user. Reply with send_to_tab to tab "4".]';

afterEach(() => {
  core.answers.length = 0;
  vi.useRealTimers();
});

const senderOf = (its: Partial<Sender>) =>
  ({
    quiet: () => 5_000,
    endsWith: () => false,
    filled: () => undefined,
    ...its,
  }) as Sender;

async function ask(
  its: Partial<Sender> | undefined,
  typed: string | null,
  before?: (sender: Sender) => void,
) {
  vi.useFakeTimers();
  const senders = new Map<number, Sender>();
  if (its) {
    const sender = senderOf(its);
    senders.set(5, sender);
    before?.(sender);
  }
  await createRoot(async (dispose) => {
    answerAgyLooks({ senders });
    await vi.advanceTimersByTimeAsync(0);
    core.look?.({ payload: { id: 7, tab: 5, typed } });
    await vi.advanceTimersByTimeAsync(4_000);
    dispose();
  });
  return core.answers;
}

test.each<[string, Partial<Sender> | undefined]>([
  ["empty", { input: () => "" }],
  ["draft", { input: () => "my words" }],
  ["away", { input: () => undefined }],
  ["unsure", { input: () => "", quiet: () => 500 }],
  ["unsure", undefined],
])("a look finds %s", async (found, sender) => {
  expect(await ask(sender, null)).toEqual([{ id: 7, found }]);
});

test("a prompt that a folder is typed into is not free for a message", async () => {
  const folder = (sender: Sender) => {
    claim(sender, "folder", Infinity);
  };
  expect(await ask({ input: () => "" }, null, folder)).toEqual([
    { id: 7, found: "unsure" },
  ]);
  core.answers.length = 0;
  expect(await ask({ input: () => "/add-dir x" }, null, folder)).toEqual([
    { id: 7, found: "draft" },
  ]);
});

test("a free prompt is kept for the message until it was seen there", async () => {
  let asked: Sender | undefined;
  await ask({ input: () => "" }, null, (sender) => (asked = sender));
  if (!asked) throw new Error("no sender");
  // Four seconds after the look.
  expect(claim(asked, "folder", 1)).toBe(false);

  await ask({ input: () => "hi" }, "hi", (sender) => (asked = sender));
  expect(claim(asked, "folder", 1)).toBe(true);
});

test.each<[string, Partial<Sender>, string]>([
  ["whole", { input: () => `${HEAD}\nhi` }, "draft"],
  ["folded", { input: () => "[Pasted text #1 +80 lines]" }, "draft"],
  ["by its end", { input: () => undefined, endsWith: () => true }, "draft"],
  ["not at all", { input: () => "" }, "unsure"],
])("typed text shows %s", async (_how, sender, found) => {
  expect(await ask(sender, `${HEAD}\nhi`)).toEqual([{ id: 7, found }]);
});

test("only a message the core typed makes the prompt count as filled", async () => {
  const filled = vi.fn();
  const sender = { input: () => "", filled };

  await ask(sender, null);
  expect(filled).not.toHaveBeenCalled();
  await ask(sender, "hi");
  expect(filled).toHaveBeenCalledOnce();
});

test("a text's end is found at the cursor, also wrapped over many rows", async () => {
  const term = new Terminal({ cols: 26, rows: 30, allowProposedApi: true });
  const rows = [
    "> [Cerberus: a message",
    "  from tab. Is the green",
    "  build done, and are all",
    "  the prices in it?",
  ];
  await new Promise<void>((done) => {
    term.write(`${rows.join("\r\n")}\r\nstatus\x1b[4;20H`, done);
  });
  const ends = (text: string) => endsAtCursor(term.buffer.active, text);

  expect(ends("Is the green build done, and are all the prices in it?")).toBe(
    true,
  );
  expect(ends("Is the green build done, and are all the prices in")).toBe(
    false,
  );
  expect(ends("")).toBe(false);
  term.dispose();
});

test("a text's end is found beside Antigravity's list of chats too", async () => {
  const term = new Terminal({ cols: 40, rows: 30, allowProposedApi: true });
  const rows = [
    "new chat    │ > Is the green build",
    "old chat    │   done, and are all",
    "another one │   the prices in it?",
  ];
  await new Promise<void>((done) => {
    term.write(`${rows.join("\r\n")}\x1b[3;34H`, done);
  });
  const ends = (text: string) => endsAtCursor(term.buffer.active, text);

  expect(ends("Is the green build done, and are all the prices in it?")).toBe(
    true,
  );
  expect(ends("Is the green build done, and are all the prices")).toBe(false);
  term.dispose();
});
