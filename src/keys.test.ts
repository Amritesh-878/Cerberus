import { describe, expect, test } from "vitest";

import {
  asPaste,
  holdsText,
  isReloadKey,
  type KeyChord,
  keyHelp,
  movesCursor,
  moveStep,
  type PastedData,
  type Platform,
  pasteInput,
  platformOf,
  shortcutFor,
  shortcutSheet,
  terminalAction,
  terminalHandlesKey,
} from "./keys";
import { tabNumber } from "./tabNumbers";

function chord(key: string, mods: Partial<KeyChord> = {}): KeyChord {
  return {
    key,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    metaKey: false,
    ...mods,
  };
}

describe("terminalHandlesKey", () => {
  test.each([
    ["Ctrl+V", chord("v", { ctrlKey: true })],
    ["Ctrl+Shift+V", chord("V", { ctrlKey: true, shiftKey: true })],
    ["Shift+Insert", chord("Insert", { shiftKey: true })],
  ])("hands %s to the webview as a text paste", (_name, key) => {
    expect(terminalHandlesKey(key, "other")).toBe(false);
  });

  test.each([
    ["Alt+V, Claude Code's image paste", chord("v", { altKey: true })],
    ["Ctrl+Alt+V", chord("v", { ctrlKey: true, altKey: true })],
    ["Ctrl+C", chord("c", { ctrlKey: true })],
    ["Ctrl+A, start of line", chord("a", { ctrlKey: true })],
    ["Ctrl+B, Claude Code's background task", chord("b", { ctrlKey: true })],
    [
      "Ctrl+Shift+C, Claude Code's copy",
      chord("C", { ctrlKey: true, shiftKey: true }),
    ],
    ["a plain v", chord("v")],
    ["Insert", chord("Insert")],
  ])("passes %s to the program", (_name, key) => {
    expect(terminalHandlesKey(key, "other")).toBe(true);
  });

  test.each([
    ["Cmd+V, the menu's paste", chord("v", { metaKey: true })],
    ["Cmd+T, a Cerberus key", chord("t", { metaKey: true })],
  ])("keeps %s from the program on macOS", (_name, key) => {
    expect(terminalHandlesKey(key, "mac")).toBe(false);
  });

  test.each([
    ["Ctrl+V, Claude Code's image paste", chord("v", { ctrlKey: true })],
    ["Ctrl+C", chord("c", { ctrlKey: true })],
    ["Ctrl+T, Claude Code's task list", chord("t", { ctrlKey: true })],
    ["Option+B, a word back", chord("b", { altKey: true })],
  ])("passes %s to the program on macOS", (_name, key) => {
    expect(terminalHandlesKey(key, "mac")).toBe(true);
  });
});

test("typed text is one bracketed paste that can never press Enter or end itself", () => {
  const typed = asPaste("one\r\ntwo\rthree\x1b[201~\r\x03four\u009b\ttab");

  expect(typed).toBe("\x1b[200~one\ntwo\nthree[201~\nfour\ttab\x1b[201~");
  expect(typed).not.toContain("\r");
  expect(asPaste("/compact")).toBe("\x1b[200~/compact\x1b[201~");
});

test("only a key that leaves the text as it is counts as moving the cursor", () => {
  const moves = ["\x1b[D", "\x1bOC", "\x1b[H", "\x1bOF", "\x1b[1;5D", "\x1bb"];
  expect([...moves, "\x01", "\x05"].filter(movesCursor)).toHaveLength(8);
  const others = [" ", "b", "\x7f", "\x15", "\r", "\x1b", "\x1b[A", "\x1b[3~"];
  expect(others.filter(movesCursor)).toEqual([]);
});

describe("holdsText", () => {
  test.each([
    ["a key", false, "h", true],
    ["Enter", true, "\r", false],
    ["Ctrl+C", true, "\x03", false],
    ["text and a plain Enter in one write", false, "abc\r", false],
    ["Alt+Enter after typing, a newline", true, "\x1b\r", true],
    ["Alt+Enter on an empty input", false, "\x1b\r", true],
    [
      "Shift+Enter, which term.input sends through onData",
      false,
      "\x1b[13;2u",
      true,
    ],
    ["text after an Enter in one write", false, "a\rb", true],
    ["Up, which recalls the last prompt", false, "\x1b[A", true],
    ["Up in application cursor mode", false, "\x1bOA", true],
    ["Esc, which restores a queued prompt", false, "\x1b", true],
    ["a right arrow", false, "\x1b[C", true],
    ["Alt+B", false, "\x1bb", true],
    ["a focus-in report", false, "\x1b[I", false],
    ["a focus-out report", false, "\x1b[O", false],
    ["a cursor position report", false, "\x1b[12;40R", false],
    ["a device attributes report", false, "\x1b[?1;2c", false],
    ["a secondary device attributes report", false, "\x1b[>0;276;0c", false],
    ["a mouse report", false, "\x1b[<0;10;5M", false],
    ["a focus report after typing", true, "\x1b[I", true],
    ["a bracketed paste", false, "\x1b[200~hello\x1b[201~", true],
    ["a pasted line break", false, "\x1b[200~one\rtwo\x1b[201~", true],
    ["a pasted line break after typing", true, "\x1b[200~a\rb\x1b[201~", true],
    ["an empty paste", false, "\x1b[200~\x1b[201~", false],
  ])("after %s", (_name, before, data, after) => {
    expect(holdsText(before, data)).toBe(after);
  });
});

test("the platform comes from the user agent", () => {
  expect(
    platformOf(
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15",
    ),
  ).toBe("mac");
  expect(
    platformOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edg/130.0"),
  ).toBe("other");
  expect(
    platformOf(
      "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)",
    ),
  ).toBe("linux");
});

test("Linux takes Windows' Ctrl keys, never the Mac remaps", () => {
  const cmdLeft = chord("ArrowLeft", { metaKey: true });

  expect(terminalAction(cmdLeft, "shell", "linux")).toBeUndefined();
  expect(terminalAction(cmdLeft, "shell", "mac")).toEqual({
    kind: "send",
    bytes: "\x01",
  });
  expect(isReloadKey(chord("r", { ctrlKey: true }), "linux")).toBe(true);
  expect(isReloadKey(chord("r", { metaKey: true }), "linux")).toBe(false);
});

function pasted(text: string, itemTypes: string[]): PastedData {
  return {
    getData: (format) => (format === "text/plain" ? text : ""),
    items: itemTypes.map((type) => ({
      kind: type.includes("/") ? "file" : "string",
      type,
    })),
  };
}

describe("pasteInput", () => {
  test("an image with no text sends the program's image-paste key", () => {
    expect(pasteInput(pasted("", ["image/png"]), "\x1bv")).toBe("\x1bv");
    expect(pasteInput(pasted("", ["image/png"]), "\x16")).toBe("\x16");
  });

  test.each([
    [
      "text, in a program that pastes images",
      pasted("hello", ["text/plain"]),
      "\x1bv",
    ],
    ["text beside an image", pasted("hello", ["image/png"]), "\x1bv"],
    ["an image in a shell", pasted("", ["image/png"]), null],
    ["a non-image file", pasted("", ["application/pdf"]), "\x1bv"],
    ["an empty clipboard", pasted("", []), "\x1bv"],
  ])("leaves %s to xterm", (_name, data, imagePasteKey) => {
    expect(pasteInput(data, imagePasteKey)).toBeUndefined();
  });
});

describe("shortcutFor", () => {
  test.each([
    ["Ctrl+Tab", chord("Tab", { ctrlKey: true }), "nextTab"],
    [
      "Ctrl+Shift+Tab",
      chord("Tab", { ctrlKey: true, shiftKey: true }),
      "previousTab",
    ],
    ["Ctrl+Shift+T", chord("T", { ctrlKey: true, shiftKey: true }), "newTab"],
    ["Ctrl+Shift+N", chord("N", { ctrlKey: true, shiftKey: true }), "pickTab"],
    ["Ctrl+Shift+W", chord("W", { ctrlKey: true, shiftKey: true }), "closeTab"],
    [
      "Ctrl+Shift+A",
      chord("A", { ctrlKey: true, shiftKey: true }),
      "nextWaiting",
    ],
    ["Ctrl+Shift+B", chord("B", { ctrlKey: true, shiftKey: true }), "panel"],
  ])("maps %s", (_name, key, shortcut) => {
    expect(shortcutFor(key, "other")).toBe(shortcut);
  });

  test.each([
    ["Ctrl+T, Claude Code's task list", chord("t", { ctrlKey: true })],
    ["Ctrl+W, delete a word", chord("w", { ctrlKey: true })],
    ["Ctrl+N, next line", chord("n", { ctrlKey: true })],
    ["Shift+Tab, Claude Code's mode switch", chord("Tab", { shiftKey: true })],
    ["Ctrl+C", chord("c", { ctrlKey: true })],
    ["Ctrl+A, start of line", chord("a", { ctrlKey: true })],
    ["Ctrl+B, Claude Code's background task", chord("b", { ctrlKey: true })],
    [
      "Ctrl+Shift+C, Claude Code's copy",
      chord("C", { ctrlKey: true, shiftKey: true }),
    ],
    ["Alt+V", chord("v", { altKey: true })],
    ["Ctrl+Alt+Tab", chord("Tab", { ctrlKey: true, altKey: true })],
    ["Cmd+T", chord("t", { metaKey: true })],
  ])("leaves %s to the terminal", (_name, key) => {
    expect(shortcutFor(key, "other")).toBeUndefined();
  });
});

describe("shortcutFor on macOS", () => {
  test.each([
    ["Cmd+T", chord("t", { metaKey: true }), "newTab"],
    ["Cmd+Shift+N", chord("n", { metaKey: true, shiftKey: true }), "pickTab"],
    ["Cmd+W", chord("w", { metaKey: true }), "closeTab"],
    ["Cmd+Shift+B", chord("b", { metaKey: true, shiftKey: true }), "panel"],
    [
      "Cmd+Shift+A",
      chord("a", { metaKey: true, shiftKey: true }),
      "nextWaiting",
    ],
    [
      "Cmd+Shift+], typed as }",
      chord("}", { code: "BracketRight", metaKey: true, shiftKey: true }),
      "nextTab",
    ],
    [
      "Cmd+Shift+[, typed as {",
      chord("{", { code: "BracketLeft", metaKey: true, shiftKey: true }),
      "previousTab",
    ],
    ["Ctrl+Tab", chord("Tab", { ctrlKey: true }), "nextTab"],
    [
      "Ctrl+Shift+Tab",
      chord("Tab", { ctrlKey: true, shiftKey: true }),
      "previousTab",
    ],
  ])("maps %s", (_name, key, shortcut) => {
    expect(shortcutFor(key, "mac")).toBe(shortcut);
  });

  test.each([
    ["Ctrl+T, Claude Code's task list", chord("t", { ctrlKey: true })],
    ["Ctrl+W, delete a word", chord("w", { ctrlKey: true })],
    ["Ctrl+Shift+T", chord("T", { ctrlKey: true, shiftKey: true })],
    ["Cmd+Option+T", chord("t", { metaKey: true, altKey: true })],
  ])("leaves %s alone", (_name, key) => {
    expect(shortcutFor(key, "mac")).toBeUndefined();
  });
});

test.each<[Platform, string]>([
  ["other", "Ctrl+Shift+T"],
  ["mac", "Cmd+T"],
])(
  "every chord the %s start page lists is one Cerberus answers to",
  (platform, newTab) => {
    const help = keyHelp(platform);
    const listed = help.flatMap((h) => h.keys);
    const chords = listed.filter((keys) => keys.includes("+"));

    for (const keys of chords) {
      const mods = keys.split("+");
      const key = mods.pop() ?? "";
      const pressed = chord(key, {
        ctrlKey: mods.includes("Ctrl"),
        shiftKey: mods.includes("Shift"),
        metaKey: mods.includes("Cmd"),
      });
      expect(shortcutFor(pressed, platform), keys).toBeDefined();
    }
    expect(chords).toHaveLength(6);
    expect(listed).toContain("F2");
    expect(help.find((h) => h.does === "New tab")?.keys).toEqual([newTab]);
  },
);

describe("terminalAction on macOS", () => {
  test.each([
    ["Cmd+Left, start of line", chord("ArrowLeft", { metaKey: true }), "\x01"],
    ["Cmd+Right, end of line", chord("ArrowRight", { metaKey: true }), "\x05"],
    [
      "Cmd+Backspace, delete to start of line",
      chord("Backspace", { metaKey: true }),
      "\x15",
    ],
    ["Option+Left, a word back", chord("ArrowLeft", { altKey: true }), "\x1bb"],
    [
      "Option+Right, a word forward",
      chord("ArrowRight", { altKey: true }),
      "\x1bf",
    ],
    [
      "Option+Backspace, delete a word",
      chord("Backspace", { altKey: true }),
      "\x1b\x7f",
    ],
  ])("%s sends its bytes", (_name, key, bytes) => {
    expect(terminalAction(key, "shell", "mac")).toEqual({
      kind: "send",
      bytes,
    });
  });

  test("Cmd+C copies on a Mac only, and Ctrl+C is never taken for it", () => {
    const cmdC = chord("c", { metaKey: true });
    for (const kind of ["claude", "cli", "shell"] as const) {
      expect(terminalAction(cmdC, kind, "mac")).toEqual({ kind: "copy" });
      expect(terminalAction(cmdC, kind, "other")).toBeUndefined();
      expect(
        terminalAction(chord("c", { ctrlKey: true }), kind, "mac"),
      ).toBeUndefined();
    }
  });

  test("Cmd+K clears the screen and scrollback, Cmd+A selects all", () => {
    expect(
      terminalAction(chord("k", { metaKey: true }), "shell", "mac"),
    ).toEqual({
      kind: "clear",
    });
    expect(
      terminalAction(chord("a", { metaKey: true }), "shell", "mac"),
    ).toEqual({
      kind: "selectAll",
    });
  });

  test.each([
    ["Cmd+T, new tab", chord("t", { metaKey: true })],
    ["Cmd+W, close tab", chord("w", { metaKey: true })],
    [
      "Cmd+Shift+], next tab",
      chord("}", { code: "BracketRight", metaKey: true, shiftKey: true }),
    ],
    [
      "Cmd+Shift+[, previous tab",
      chord("{", { code: "BracketLeft", metaKey: true, shiftKey: true }),
    ],
    [
      "Cmd+Shift+A, next waiting",
      chord("a", { metaKey: true, shiftKey: true }),
    ],
    ["Cmd+V, the menu's paste", chord("v", { metaKey: true })],
    ["Ctrl+C", chord("c", { ctrlKey: true })],
    ["Ctrl+T, Claude Code's task list", chord("t", { ctrlKey: true })],
    ["Shift+Tab, Claude Code's mode switch", chord("Tab", { shiftKey: true })],
    ["Ctrl+A, start of line", chord("a", { ctrlKey: true })],
    ["Ctrl+B, Claude Code's background task", chord("b", { ctrlKey: true })],
    ["Option+B, already a word back", chord("b", { altKey: true })],
    ["a plain Left", chord("ArrowLeft")],
    ["Cmd+Shift+Left", chord("ArrowLeft", { metaKey: true, shiftKey: true })],
    ["Cmd+Option+Left", chord("ArrowLeft", { metaKey: true, altKey: true })],
  ])("leaves %s as it was", (_name, key) => {
    expect(terminalAction(key, "shell", "mac")).toBeUndefined();
  });

  test("Cmd keys the terminal does not remap still never reach xterm", () => {
    expect(terminalHandlesKey(chord("k", { metaKey: true }), "mac")).toBe(
      false,
    );
    expect(shortcutFor(chord("ArrowLeft", { metaKey: true }), "mac")).toBe(
      undefined,
    );
    expect(shortcutFor(chord("k", { metaKey: true }), "mac")).toBeUndefined();
  });
});

test.each([
  ["Ctrl+Left", chord("ArrowLeft", { ctrlKey: true })],
  ["Alt+Left", chord("ArrowLeft", { altKey: true })],
  ["Alt+Backspace", chord("Backspace", { altKey: true })],
  ["Ctrl+Backspace", chord("Backspace", { ctrlKey: true })],
  ["Ctrl+K", chord("k", { ctrlKey: true })],
  ["Ctrl+A", chord("a", { ctrlKey: true })],
  ["Win+Left", chord("ArrowLeft", { metaKey: true })],
])("Windows leaves %s to xterm", (_name, key) => {
  expect(terminalAction(key, "shell", "other")).toBeUndefined();
});

describe("Shift+Enter", () => {
  const shiftEnter = chord("Enter", { shiftKey: true });
  const newline = { kind: "send", bytes: "\x1b[13;2u" };

  test.each<Platform>(["other", "mac"])(
    "on %s makes a newline in a Claude Code tab",
    (platform) => {
      expect(terminalAction(shiftEnter, "claude", platform)).toEqual(newline);
    },
  );

  test.each<Platform>(["other", "mac"])(
    "on %s sends Ctrl+J, the documented newline, in a Antigravity CLI or Codex CLI tab",
    (platform) => {
      expect(terminalAction(shiftEnter, "cli", platform)).toEqual({
        kind: "send",
        bytes: "\n",
      });
      expect(terminalAction(chord("Enter"), "cli", platform)).toBeUndefined();
    },
  );

  test.each<Platform>(["other", "mac"])(
    "on %s stays Enter in a shell",
    (platform) => {
      expect(terminalAction(shiftEnter, "shell", platform)).toBeUndefined();
    },
  );

  test.each<[string, KeyChord, Platform]>([
    ["Enter", chord("Enter"), "other"],
    ["Enter", chord("Enter"), "mac"],
    ["Alt+Enter", chord("Enter", { altKey: true }), "other"],
    ["Option+Enter", chord("Enter", { altKey: true }), "mac"],
    [
      "Ctrl+Shift+Enter",
      chord("Enter", { ctrlKey: true, shiftKey: true }),
      "other",
    ],
    [
      "Cmd+Shift+Enter",
      chord("Enter", { metaKey: true, shiftKey: true }),
      "mac",
    ],
  ])(
    "leaves %s on %s to xterm in a Claude Code tab",
    (_name, key, platform) => {
      expect(terminalAction(key, "claude", platform)).toBeUndefined();
    },
  );

  test("leaves the macOS editing keys working in a Claude Code tab", () => {
    expect(
      terminalAction(chord("ArrowLeft", { altKey: true }), "claude", "mac"),
    ).toEqual({ kind: "send", bytes: "\x1bb" });
  });
});

describe("isReloadKey", () => {
  test.each([
    ["F5", chord("F5")],
    ["Ctrl+F5", chord("F5", { ctrlKey: true })],
    ["Shift+F5", chord("F5", { shiftKey: true })],
    ["Ctrl+R", chord("r", { ctrlKey: true })],
    ["Ctrl+Shift+R", chord("R", { ctrlKey: true, shiftKey: true })],
  ])("%s reloads on Windows", (_name, key) => {
    expect(isReloadKey(key, "other")).toBe(true);
  });

  test.each([
    ["Cmd+R", chord("r", { metaKey: true })],
    ["Cmd+Shift+R", chord("R", { metaKey: true, shiftKey: true })],
    ["F5", chord("F5")],
  ])("%s reloads on macOS", (_name, key) => {
    expect(isReloadKey(key, "mac")).toBe(true);
  });

  test.each<[string, KeyChord, Platform]>([
    ["a plain r", chord("r"), "other"],
    ["Alt+R", chord("r", { altKey: true }), "other"],
    ["Ctrl+T", chord("t", { ctrlKey: true }), "other"],
    [
      "Ctrl+R, the shell's reverse search",
      chord("r", { ctrlKey: true }),
      "mac",
    ],
    ["Cmd+Option+R", chord("r", { metaKey: true, altKey: true }), "mac"],
  ])("%s is not a reload", (_name, key, platform) => {
    expect(isReloadKey(key, platform)).toBe(false);
  });
});

// The sheet names arrow keys as a person reads them.
const ARROWS: Readonly<Record<string, string>> = {
  Up: "ArrowUp",
  Down: "ArrowDown",
};

test.each([
  ["Alt+Up", chord("ArrowUp", { altKey: true }), -1],
  ["Alt+Down", chord("ArrowDown", { altKey: true }), 1],
  ["plain Up", chord("ArrowUp"), undefined],
  [
    "Ctrl+Alt+Down",
    chord("ArrowDown", { altKey: true, ctrlKey: true }),
    undefined,
  ],
])("%s on a sidebar row moves it by %s", (_name, key, step) => {
  expect(moveStep(key)).toBe(step);
});

describe("the shortcuts sheet", () => {
  test("opens on Ctrl+Shift+/ on Windows and Cmd+/ on macOS, by physical key", () => {
    const shifted = chord("?", { ctrlKey: true, shiftKey: true });
    expect(shortcutFor({ ...shifted, code: "Slash" }, "other")).toBe(
      "shortcuts",
    );
    expect(shortcutFor(chord("/", { metaKey: true }), "mac")).toBe("shortcuts");
  });

  test("leaves Ctrl+/ to the terminal", () => {
    expect(
      shortcutFor({ ...chord("/", { ctrlKey: true }), code: "Slash" }, "other"),
    ).toBeUndefined();
  });

  test.each<Platform>(["other", "mac"])(
    "on %s it lists every chord Cerberus answers to",
    (platform) => {
      const listed = shortcutSheet(platform)
        .flatMap((s) => s.rows)
        .flatMap((r) => r.keys)
        .filter((keys) => keys.includes("+"));

      for (const keys of listed) {
        const mods = keys.split("+");
        const key = mods.pop() ?? "";
        const pressed = chord(ARROWS[key] ?? key, {
          ctrlKey: mods.includes("Ctrl"),
          shiftKey: mods.includes("Shift"),
          altKey: mods.includes("Option") || mods.includes("Alt"),
          metaKey: mods.includes("Cmd"),
        });
        const known =
          shortcutFor(pressed, platform) ??
          terminalAction(pressed, "claude", platform) ??
          moveStep(pressed) ??
          tabNumber(pressed, platform);
        expect(known, keys).toBeDefined();
      }
    },
  );

  test("on macOS it also lists the terminal's editing keys, and both alternates for switching tabs", () => {
    const [tabs, , terminal] = shortcutSheet("mac");

    expect(tabs?.rows.find((r) => r.does === "Next tab")?.keys).toEqual([
      "Cmd+Shift+]",
      "Ctrl+Tab",
    ]);
    expect(terminal?.rows.map((r) => r.does)).toContain("Clear the screen");
    expect(shortcutSheet("other").map((s) => s.title)).toEqual([
      "Tabs",
      "Claude Code",
    ]);
  });

  test.each<Platform>(["other", "mac"])(
    "on %s it lists Shift+Enter for a newline in Claude Code",
    (platform) => {
      const claude = shortcutSheet(platform).find(
        (s) => s.title === "Claude Code",
      );
      expect(claude?.rows).toEqual([
        { does: "New line in a message", keys: ["Shift+Enter"] },
      ]);
    },
  );
});

test("Ctrl+C leaves Antigravity's input as it was, while Enter empties it", () => {
  expect(holdsText(true, "\x03", "cli")).toBe(true);
  expect(holdsText(false, "\x03", "cli")).toBe(false);
  expect(holdsText(true, "\r", "cli")).toBe(false);
  expect(holdsText(true, "\x03", "claude")).toBe(false);
});
