import { Terminal } from "@xterm/xterm";
import { expect, test } from "vitest";

import { agyInput, holdsOnly } from "./agyInput";

const RULE = "─".repeat(60);

/** What is read off a screen drawn from `rows`, with the cursor put at `row` and `col`, both from 0. */
async function read(rows: string[], row: number, col: number) {
  const term = new Terminal({ cols: 60, rows: 12, allowProposedApi: true });
  const text = `${rows.join("\r\n")}\x1b[${String(row + 1)};${String(col + 1)}H`;
  await new Promise<void>((done) => {
    term.write(text, done);
  });
  const input = agyInput(term.buffer.active);
  term.dispose();
  return input;
}

const box = (line: string, under = RULE) => [
  "  Plain reply.",
  RULE,
  line,
  under,
];

test("an input with nothing in it is empty, also with the mode's grey hint or the context below", async () => {
  expect(await read(box("> "), 2, 2)).toBe("");
  const hint = "> \x1b[90mPlan mode: research & plan only\x1b[m";
  expect(await read(box(hint), 2, 2)).toBe("");
  const context = `${"─".repeat(50)} ctx 3% ─`;
  expect(await read(box("> ", context), 2, 2)).toBe("");
});

test("a draft is read whole, and spaces alone are one too", async () => {
  expect(await read(box("> draft"), 2, 7)).toBe("draft");
  expect(await read(box("> draft"), 2, 2), "the cursor moved home").toBe(
    "draft",
  );
  expect(await read(box("> "), 2, 4)).toBe(" ");
  expect(await read(["", RULE, "> a", "", RULE], 3, 2)).toBe("a\n");
});

test("a wrapped command is the same command, and one with more in it is not", async () => {
  const rows = [RULE, "> /add-dir C:\\code\\my long", "  folder name", RULE];
  const input = await read(rows, 2, 13);

  expect(
    holdsOnly(input, String.raw`/add-dir C:\code\my long folder name`),
  ).toBe(true);
  expect(holdsOnly(input, String.raw`/add-dir C:\code\my long`)).toBe(false);
  expect(holdsOnly(undefined, "/add-dir x")).toBe(false);
});

test("beside the list of chats the input is read from its own pane", async () => {
  const side = "  ▾ Recent  1        ";
  const rule = "─".repeat(30);
  const rows = [`${side}│ ${rule}`, `${side}│ > hi`, `${side}│ ${rule}`];

  expect(await read(rows, 1, 27)).toBe("hi");
  expect(await read(rows, 1, 3), "the list has the keyboard").toBeUndefined();
});

test("a question, a menu and another prompt hold no input", async () => {
  const question = [RULE, "Run this command?", "> 1. Yes, run command", RULE];
  expect(await read(question, 2, 2)).toBeUndefined();
  expect(await read(["> Yes, I trust this folder", "  No, exit"], 0, 2)).toBe(
    undefined,
  );
  expect(await read(box("> "), 0, 2)).toBeUndefined();
  expect(await read(box("! ls"), 2, 4)).toBeUndefined();
  expect(await read(["PS C:\\code>"], 0, 11)).toBeUndefined();
});
