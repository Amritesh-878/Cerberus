import { expect, test } from "vitest";

import { dropPoint, dropText, paneAt, quotePath } from "./fileDrop";

const SPACED = String.raw`C:\Users\a\My Files\it's "here".txt`;

test("a path with nothing special is typed as it is for every program", () => {
  for (const quoting of [
    "powershell",
    "cmd",
    "posix",
    "fish",
    "plain",
  ] as const) {
    expect(quotePath("/home/a/notes.txt", quoting)).toBe("/home/a/notes.txt");
  }
  expect(quotePath(String.raw`C:\Users\a\notes.txt`, "powershell")).toBe(
    String.raw`C:\Users\a\notes.txt`,
  );
  expect(quotePath(String.raw`C:\Users\a\notes.txt`, "cmd")).toBe(
    String.raw`C:\Users\a\notes.txt`,
  );
});

test("PowerShell single-quotes a path and doubles each single quote, curly ones too", () => {
  expect(quotePath(SPACED, "powershell")).toBe(
    String.raw`'C:\Users\a\My Files\it''s "here".txt'`,
  );
  expect(quotePath(String.raw`C:\a\$x ‘q’.txt`, "powershell")).toBe(
    String.raw`'C:\a\$x ‘‘q’’.txt'`,
  );
  // A comma would make PowerShell read two values.
  expect(quotePath(String.raw`C:\a\b,c.txt`, "powershell")).toBe(
    String.raw`'C:\a\b,c.txt'`,
  );
});

test("cmd double-quotes a path with a space or a character it splits on", () => {
  expect(quotePath(String.raw`C:\My Files\a.txt`, "cmd")).toBe(
    String.raw`"C:\My Files\a.txt"`,
  );
  expect(quotePath(String.raw`C:\a&b\c.txt`, "cmd")).toBe(
    String.raw`"C:\a&b\c.txt"`,
  );
});

test("bash and zsh single-quote a path and close and reopen around a single quote", () => {
  expect(quotePath(`/home/a/My Files/it's "here".txt`, "posix")).toBe(
    `'/home/a/My Files/it'\\''s "here".txt'`,
  );
  expect(quotePath("/home/a/$HOME*.txt", "posix")).toBe(`'/home/a/$HOME*.txt'`);
  // Git Bash reads a Windows path's backslashes only inside quotes.
  expect(quotePath(String.raw`C:\Users\a\notes.txt`, "posix")).toBe(
    String.raw`'C:\Users\a\notes.txt'`,
  );
});

test("csh and tcsh also escape `!`, which they expand inside single quotes", () => {
  expect(quotePath("/tmp/!missing it's.txt", "csh")).toBe(
    String.raw`'/tmp/\!missing it'\''s.txt'`,
  );
  expect(quotePath("/home/a/notes.txt", "csh")).toBe("/home/a/notes.txt");
});

test("fish single-quotes a path and escapes its backslashes and single quotes", () => {
  expect(quotePath(`/home/a/My Files/it's.txt`, "fish")).toBe(
    String.raw`'/home/a/My Files/it\'s.txt'`,
  );
  expect(quotePath(String.raw`/home/a/back\slash`, "fish")).toBe(
    String.raw`'/home/a/back\\slash'`,
  );
});

test("Claude Code, Antigravity and Codex get a path as it is, double-quoted only with a space", () => {
  expect(quotePath("/home/a/shot.png", "plain")).toBe("/home/a/shot.png");
  expect(quotePath(String.raw`C:\My Files\shot.png`, "plain")).toBe(
    String.raw`"C:\My Files\shot.png"`,
  );
  expect(quotePath(`/home/a/say "hi".png`, "plain")).toBe(
    String.raw`"/home/a/say \"hi\".png"`,
  );
});

test("several paths are typed in order, separated and followed by a space, with no Enter", () => {
  const text = dropText(
    [
      String.raw`C:\a\one.txt`,
      String.raw`C:\My Files\two.png`,
      String.raw`C:\a`,
    ],
    "powershell",
  );

  expect(text).toBe(String.raw`C:\a\one.txt 'C:\My Files\two.png' C:\a` + " ");
  expect(text).not.toMatch(/[\r\n]/);
});

test("a path holding a line break or another control character is left out, so a drop never sends", () => {
  const text = dropText(
    ["/home/a/ok.txt", "/home/a/evil\nrm -rf ~", "/home/a/bell\u0007", ""],
    "posix",
  );

  expect(text).toBe("/home/a/ok.txt ");
  expect(dropText(["/home/a/evil\r"], "plain")).toBe("");
  expect(dropText([], "plain")).toBe("");
});

test("Windows reports a drop in physical pixels, macOS and Linux in the view's own points", () => {
  expect(dropPoint({ x: 300, y: 150 }, "other", 1.5)).toEqual({
    x: 200,
    y: 100,
  });
  expect(dropPoint({ x: 300, y: 150 }, "mac", 2)).toEqual({ x: 300, y: 150 });
  expect(dropPoint({ x: 300, y: 150 }, "linux", 2)).toEqual({
    x: 300,
    y: 150,
  });
});

test("only a shown tab's pane takes a drop", () => {
  document.body.innerHTML = `
    <div class="tab-view shown" data-tab="4"><div class="terminal"><canvas></canvas></div></div>
    <div class="tab-view" data-tab="5"><div class="terminal"></div></div>
    <div class="tab-view shown file-view"><p>file</p></div>
    <nav class="sidebar"><button>tab</button></nav>`;

  expect(paneAt(document.querySelector("canvas"))).toBe(4);
  expect(paneAt(document.querySelector('[data-tab="5"] .terminal'))).toBe(
    undefined,
  );
  expect(paneAt(document.querySelector(".file-view p"))).toBe(undefined);
  expect(paneAt(document.querySelector("nav button"))).toBe(undefined);
  expect(paneAt(null)).toBe(undefined);
  document.body.innerHTML = "";
});
