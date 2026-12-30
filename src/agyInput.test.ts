import { Terminal } from "@xterm/xterm";
import { expect, test } from "vitest";

import { agyInput, holds, holdsOnly, isBlankDraft } from "./agyInput";

const RULE = "─".repeat(60);

/** What is read off a screen drawn from `rows`, with the cursor put at `row` and `col`, both from 0. */
async function read(rows: string[], row: number, col: number, before = "") {
  const term = new Terminal({ cols: 60, rows: 12, allowProposedApi: true });
  const text = `${before}${rows.join("\r\n")}\x1b[${String(row + 1)};${String(col + 1)}H`;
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
  expect([" ", "\n", "", " a", undefined].map(isBlankDraft)).toEqual([
    true,
    true,
    false,
    false,
    false,
  ]);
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

test("a draft that holds lines like the box's own is still read whole", async () => {
  const drawn = ["> see", `  ${"─".repeat(20)}`, "  ", `  ${"─".repeat(20)}`];
  expect(await read([RULE, ...drawn, RULE], 3, 2)).toBe(
    ["see", "─".repeat(20), "", "─".repeat(20)].join("\n"),
  );
  expect(await read(box("> a │ > "), 2, 8)).toBe("a │ >");
  const framed = [`  │ ${"─".repeat(9)}`, "  │ > ", `  │ ${"─".repeat(9)}`];
  expect(await read([RULE, "> x", ...framed, RULE], 3, 6)).toContain("x\n│");
});

test("a grey hint that wraps is no draft, and empty lines are one", async () => {
  const grey = (text: string) => `\x1b[90m${text}\x1b[m`;
  const hint = [RULE, `> ${grey("Plan mode:")}`, `  ${grey("research")}`, RULE];
  expect(await read(hint, 1, 2)).toBe("");
  expect(await read([RULE, "> ", "  ", RULE], 1, 2)).toBe("\n");
  const half = [RULE, `> ${grey("Plan mode:")}`, "  mine", RULE];
  expect(await read(half, 1, 2)).toContain("mine");
});

test("wide characters are read as typed, also wrapped at a column they don't fit in", async () => {
  const command = "/add-dir C:\\code\\日本";
  const rows = [RULE, "> /add-dir C:\\code\\日", "  本", RULE];
  const input = await read(rows, 2, 4);
  expect(holdsOnly(input, command)).toBe(true);
  expect(holds(`x${input ?? ""}`, command)).toBe(true);
  expect(holds("/add-dir C:\\code", command)).toBe(false);

  const side = "  日本語の話        ";
  const rule = "─".repeat(30);
  const beside = [`${side}│ ${rule}`, `${side}│ > 日本`, `${side}│ ${rule}`];
  expect(await read(beside, 1, 32)).toBe("日本");
});

test("the input is read off the alternate screen, and never from what scrolled away", async () => {
  const lines = "older line\r\n".repeat(30);
  const alternate = `${lines}\x1b[?1049h\x1b[H`;
  expect(await read(box("> draft"), 2, 7, alternate)).toBe("draft");
  expect(await read(box("> "), 2, 2, alternate)).toBe("");

  const scrolled = `${lines}\x1b[2J\x1b[H`;
  expect(await read(box("> draft"), 2, 7, scrolled)).toBe("draft");
  const beside = ["  chats  │ " + "─".repeat(30), "  hi     │ > draft"];
  const pane = [...beside, beside[0] ?? ""];
  expect(await read(pane, 1, 18, scrolled)).toBe("draft");
  const away = `${RULE}\r\n${"\r\n".repeat(11)}\x1b[H`;
  expect(await read(["> hi", RULE], 0, 4, away)).toBeUndefined();
});
