import { describe, expect, test } from "vitest";

import {
  bindingsFor,
  holders,
  type KeyChord,
  keyHelp,
  keysOf,
  type Platform,
  rebind,
  recordKeys,
  savedFrom,
  type SavedShortcuts,
  type Shortcut,
  shortcutFor,
} from "./keys";
import { menuKeys } from "./shortcutKeys";

function press(keys: string, more: Partial<KeyChord> = {}): KeyChord {
  const mods = keys.split("+");
  const key = mods.pop() ?? "";
  return {
    key,
    ctrlKey: mods.includes("Ctrl"),
    altKey: mods.includes("Alt") || mods.includes("Option"),
    shiftKey: mods.includes("Shift"),
    metaKey: mods.includes("Cmd"),
    ...more,
  };
}

const ALT_GR = { getModifierState: (key: string) => key === "AltGraph" };

function recorded(chord: KeyChord, platform: Platform = "other"): string {
  const got = recordKeys(chord, platform);
  if (got.kind !== "keys")
    throw new Error(`${got.kind}: ${JSON.stringify(got)}`);
  return got.keys;
}

function why(chord: KeyChord, platform: Platform = "other"): string {
  const got = recordKeys(chord, platform);
  if (got.kind !== "refused") throw new Error(got.kind);
  return got.why;
}

/** What a press does once `newTab` was given the keys `chord` records. */
function newTabOn(chord: KeyChord, platform: Platform = "other") {
  const saved = { newTab: [recorded(chord, platform)] };
  return (pressed: KeyChord) =>
    shortcutFor(pressed, platform, bindingsFor(saved, platform));
}

describe("keys that are refused", () => {
  test.each([
    ["a", "for typing"],
    ["Shift+A", "for typing"],
    ["Tab", "for typing"],
    ["ArrowUp", "for typing"],
    ["Ctrl+Shift+C", "copies"],
    ["Ctrl+Insert", "copies"],
    ["Ctrl+Shift+V", "pastes"],
    ["Shift+Insert", "pastes"],
    ["Alt+v", "pastes an image"],
    ["Alt+F4", "closes the window"],
    ["F5", "reload"],
    ["Ctrl+Shift+R", "reload"],
    ["F2", "renames"],
    ["Alt+ArrowUp", "moves a row up"],
    ["Alt+ArrowDown", "moves a row down"],
    ["Shift+Enter", "new line"],
    ["Cmd+K", "Windows or Super key"],
    ...["c", "d", "z", "v", "t", "b", "r"].map((key) => [
      `Ctrl+${key}`,
      "Claude Code and shells need",
    ]),
    ["Shift+Tab", "Claude Code and shells need"],
    ["Ctrl+Escape", "Claude Code and shells need"],
    ["Alt+Enter", "Claude Code and shells need"],
  ])("%s on Windows", (keys, reason) => {
    expect(why(press(keys))).toContain(reason);
    expect(why(press(keys))).not.toContain("\n");
  });

  test.each([
    ["Cmd+c", "Copy the selection"],
    ["Cmd+v", "pastes"],
    ["Cmd+q", "quits"],
    ["Cmd+h", "hides"],
    ["Cmd+r", "reload"],
    ["Cmd+Shift+R", "reload"],
    ["Cmd+k", "Clear the screen"],
    ["Cmd+ArrowLeft", "Start of line"],
    ["Option+Backspace", "Delete word back"],
    ["Ctrl+c", "Claude Code and shells need"],
    ["Ctrl+r", "Claude Code and shells need"],
    ["b", "Add Cmd, Ctrl or Option"],
  ])("%s on macOS", (keys, reason) => {
    expect(why(press(keys), "mac")).toContain(reason);
  });

  test("AltGr is typing, though it arrives as Ctrl+Alt", () => {
    const at = press("Ctrl+Alt+@", { code: "KeyQ", ...ALT_GR });
    expect(why(at)).toContain("AltGr");
    const bound = bindingsFor({ newTab: ["Ctrl+Alt+Q"] }, "other");
    const q = press("Ctrl+Alt+q", { code: "KeyQ" });
    expect(shortcutFor(q, "other", bound)).toBe("newTab");
    expect(shortcutFor({ ...q, ...ALT_GR }, "other", bound)).toBeUndefined();
  });

  test("Alt with the number pad types a character on Windows, and is no shortcut there", () => {
    const pad = press("Alt+1", { code: "Numpad1" });
    expect(why(pad)).toContain("number pad");
    expect(shortcutFor(pad, "other")).toBeUndefined();
    expect(shortcutFor(press("Alt+1", { code: "Digit1" }), "other")).toBe(
      "projectCards",
    );
    expect(shortcutFor(pad, "linux")).toBe("projectCards");
  });

  test("on a Mac, Option with a digit still types, and Cmd with it opens a tab of the panel", () => {
    const at = { code: "Digit2" };
    expect(shortcutFor(press("Option+@", at), "mac")).toBeUndefined();
    expect(shortcutFor(press("Cmd+Option+@", at), "mac")).toBe("sessionCards");
  });

  test("a modifier alone keeps waiting, and an unknown key is refused", () => {
    for (const key of ["Control", "Shift", "Alt", "AltGraph", "Meta"]) {
      expect(recordKeys(press(key), "other")).toEqual({ kind: "waiting" });
    }
    expect(why(press("Ctrl+BrowserBack"))).toContain("can't read");
  });

  test.each<Platform>(["other", "linux", "mac"])(
    "no default on %s is refused or doubled",
    (platform) => {
      const usual = bindingsFor(undefined, platform);
      for (const b of usual) {
        // Saved as a change, it stays; a refused or doubled one would leave another action without keys.
        expect(holders(usual, b.keys, platform)).toEqual([b]);
        const mods = b.keys.split("+");
        const digit = /^\d$/.exec(mods.at(-1) ?? "")?.[0];
        // A Mac tells a digit held with Option only by its place.
        const place = digit === undefined ? {} : { code: `Digit${digit}` };
        const got = recordKeys(press([...mods].join("+"), place), platform);
        expect(got, b.keys).toMatchObject({ kind: "keys", keys: b.keys });
      }
    },
  );
});

test.each([
  ["Ctrl+k", "Ctrl+K", true],
  ["Ctrl+Alt+k", "Ctrl+Alt+K", true],
  ["F8", "F8", true],
  ["Shift+F8", "Shift+F8", true],
  ["Ctrl+ArrowLeft", "Ctrl+ArrowLeft", true],
  ["Ctrl+Shift+K", "Ctrl+Shift+K", false],
  ["Ctrl+.", "Ctrl+.", false],
  ["Ctrl+2", "Ctrl+2", false],
  ["Ctrl+3", "Ctrl+3", true],
  ["Ctrl+8", "Ctrl+8", true],
  ["Ctrl+9", "Ctrl+9", false],
])(
  "%s is allowed, and says whether a terminal loses it",
  (keys, saved, fromTerminal) => {
    expect(recordKeys(press(keys), "other")).toEqual({
      kind: "keys",
      keys: saved,
      fromTerminal,
    });
  },
);

describe("layouts", () => {
  test("a sign is told by its key, with Shift or not", () => {
    const shifted = press("Ctrl+Shift+:", { code: "Semicolon" });
    expect(recorded(shifted)).toBe("Ctrl+Shift+;");
    expect(newTabOn(shifted)(shifted)).toBe("newTab");
    expect(newTabOn(shifted)(press("Ctrl+;", { code: "Semicolon" }))).toBe(
      undefined,
    );
    const digit = press("Ctrl+Shift+!", { code: "Digit1" });
    expect(recorded(digit)).toBe("Ctrl+Shift+1");
    expect(newTabOn(digit)(digit)).toBe("newTab");
  });

  test("a German umlaut shows as the user knows it and works at its place", () => {
    const chord = press("Ctrl+Shift+Ü", { code: "BracketLeft" });
    const saved = { newTab: [recorded(chord)] };
    const now = bindingsFor(saved, "other");

    expect(keysOf("newTab", now)).toBe("Ctrl+Shift+Ü");
    expect(shortcutFor(chord, "other", now)).toBe("newTab");
    expect(
      shortcutFor(press("Ctrl+Shift+ü", { code: "BracketLeft" }), "other", now),
    ).toBe("newTab");
  });

  test("a French digit key shows its digit, with Shift or not", () => {
    expect(recorded(press("Ctrl+é", { code: "Digit2", keyCode: 50 }))).toBe(
      "Ctrl+2",
    );
  });

  test("a French letter follows the letter, not its place", () => {
    const a = press("Ctrl+a", { code: "KeyQ", keyCode: 65 });
    expect(recorded(a)).toBe("Ctrl+A");
    expect(newTabOn(a)(a)).toBe("newTab");
  });

  test("on a Cyrillic layout the Latin letter on the key counts, defaults included", () => {
    const k = press("Ctrl+Alt+л", { code: "KeyK", keyCode: 75 });
    expect(recorded(k)).toBe("Ctrl+Alt+K");
    expect(newTabOn(k)(k)).toBe("newTab");
    expect(newTabOn(k)(press("Ctrl+Alt+k", { code: "KeyK" }))).toBe("newTab");
    expect(
      shortcutFor(
        press("Ctrl+Shift+Е", { code: "KeyT", keyCode: 84 }),
        "other",
      ),
    ).toBe("newTab");
  });

  test("Option on a Mac makes another character, and the key's own shows", () => {
    const chord = press("Option+∆", { code: "KeyJ", keyCode: 74 });
    expect(recorded(chord, "mac")).toBe("Option+J");
    expect(newTabOn(chord, "mac")(chord)).toBe("newTab");
    // The A key of a French keyboard sits where a US one has Q.
    const french = press("Option+â", { code: "KeyQ", keyCode: 65 });
    expect(recorded(french, "mac")).toBe("Option+A");
    expect(newTabOn(chord, "mac")({ ...chord, ...ALT_GR })).toBe("newTab");
    const dead = press("Option+Dead", { code: "KeyE", keyCode: 0 });
    expect(recorded(dead, "mac")).toBe("Option+E");
  });

  test("the default for the next tab works at its place on a German Mac", () => {
    const plus = press("Cmd+Shift+*", { code: "BracketRight" });
    expect(shortcutFor(plus, "mac")).toBe("nextTab");
  });

  test("one press that is two actions' keys goes to the one the user chose", () => {
    // Shift+7 types / on a German layout, which is also the sheet's default.
    const slash = press("Ctrl+Shift+/", { code: "Digit7" });
    const usual = bindingsFor(undefined, "other");
    expect(
      holders(usual, recorded(slash), "other", slash).map((b) => b.shortcut),
    ).toEqual(["shortcuts"]);
    expect(newTabOn(slash)(slash)).toBe("newTab");
  });
});

describe("what is saved", () => {
  const of = (saved: SavedShortcuts, platform: Platform = "other") => {
    const now = bindingsFor(saved, platform);
    return (shortcut: Shortcut) =>
      now.filter((b) => b.shortcut === shortcut).map((b) => b.keys);
  };

  test("only the changes, by action, with the other set of a pair left as the default", () => {
    const usual = bindingsFor(undefined, "mac");
    const next = { shortcut: "nextTab", slot: 1 } as const;
    const now = rebind(usual, next, "Cmd+Option+N");

    const saved = savedFrom(now);

    expect(saved).toEqual({ nextTab: [null, "Cmd+Option+N"] });
    expect(bindingsFor(saved, "mac")).toEqual(now);
    expect(savedFrom(rebind(now, next, "Ctrl+Tab"))).toEqual({});
  });

  test("no keys is a change of its own", () => {
    const now = rebind(
      bindingsFor(undefined, "other"),
      {
        shortcut: "panel",
        slot: 0,
      },
      "",
    );
    expect(savedFrom(now)).toEqual({ panel: [""] });
    expect(of({ panel: [""] })("panel")).toEqual([""]);
    expect(shortcutFor(press("Ctrl+Shift+B"), "other", now)).toBeUndefined();
  });

  test("an action this version doesn't know stays in the file", () => {
    const before = { later: ["F9"], panel: ["F8"] };
    const now = rebind(
      bindingsFor(before, "other"),
      { shortcut: "panel", slot: 0 },
      "Ctrl+Shift+B",
    );
    expect(savedFrom(now, before)).toEqual({ later: ["F9"] });
  });

  test.each([
    ["unknown", "Hyper+K"],
    ["unknown", "Ctrl+Banana"],
    ["unknown", "Ctrl+"],
    ["refused", "Ctrl+C"],
    ["refused", "K"],
    ["another system's", "Cmd+J"],
  ])("%s keys, %s, count as the default", (_why, keys) => {
    expect(of({ newTab: [keys] })("newTab")).toEqual(["Ctrl+Shift+T"]);
  });

  test("of two actions saved with one chord the second keeps its default", () => {
    const now = of({ newTab: ["F8"], panel: ["F8"] });
    expect(now("newTab")).toEqual(["F8"]);
    expect(now("panel")).toEqual(["Ctrl+Shift+B"]);
  });

  test("a default never takes keys the user gave to something else", () => {
    const now = of({ newTab: ["Ctrl+Shift+B"] });
    expect(now("newTab")).toEqual(["Ctrl+Shift+B"]);
    expect(now("panel")).toEqual([""]);
  });

  test("two actions can trade their defaults", () => {
    const now = of({ newTab: ["Ctrl+Shift+B"], panel: ["Ctrl+Shift+T"] });
    expect(now("newTab")).toEqual(["Ctrl+Shift+B"]);
    expect(now("panel")).toEqual(["Ctrl+Shift+T"]);
  });
});

test("the start page lists the new keys and leaves out an action without any", () => {
  const help = keyHelp(
    "other",
    bindingsFor({ newTab: ["F8"], closeTab: [""], nextTab: [""] }, "other"),
  );
  expect(help.find((h) => h.does === "New tab")?.keys).toEqual(["F8"]);
  expect(help.some((h) => h.does === "Close tab")).toBe(false);
  expect(help.find((h) => h.does === "Switch tabs")?.keys).toEqual([
    "Ctrl+Shift+Tab",
  ]);
});

describe("the macOS menu's keys", () => {
  test("follow the changes, and an item without keys shows none", () => {
    expect(menuKeys(bindingsFor(undefined, "mac"), false)).toEqual({
      settings: "Cmd+,",
      shortcuts: "Cmd+/",
      quit: "Cmd+Q",
    });
    const changed = bindingsFor(
      { settings: ["Cmd+Option+J"], shortcuts: [""] },
      "mac",
    );
    expect(menuKeys(changed, false)).toEqual({
      settings: "Cmd+Option+J",
      shortcuts: null,
      quit: "Cmd+Q",
    });
  });

  test("a key told by its place is left to the page", () => {
    const changed = bindingsFor({ settings: ["Cmd+Ü BracketLeft"] }, "mac");
    expect(menuKeys(changed, false).settings).toBeNull();
  });

  test("are all gone while a row waits for keys", () => {
    expect(menuKeys(bindingsFor(undefined, "mac"), true)).toEqual({
      settings: null,
      shortcuts: null,
      quit: null,
    });
  });
});
