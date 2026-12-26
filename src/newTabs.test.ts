import { expect, test } from "vitest";

import type { Profiles } from "./accounts";
import { CHOICES, SAVED } from "./harness";
import {
  defaultEntry,
  missingDefault,
  newTabEntries,
  newTabLabel,
  pickerEntries,
} from "./newTabs";
import type { ProgramChoice } from "./pty";

function program(
  id: string,
  label: string,
  path: string | null = `/bin/${id}`,
): ProgramChoice {
  return {
    id,
    label,
    program: path,
    args: [],
    imagePasteKey: null,
    isShell: false,
    installCommand: null,
    installShell: null,
    searched: null,
  };
}

// As the core lists them: the shells sit between Claude Code and the others.
const ALL = [
  ...CHOICES,
  program("agy", "Antigravity CLI"),
  program("codex", "Codex CLI"),
];

function without(...ids: string[]): ProgramChoice[] {
  return ALL.map((p) => (ids.includes(p.id) ? { ...p, program: null } : p));
}

function saved(newTabProgram: string | null): Profiles {
  return { ...SAVED, newTabProgram };
}

test("with nothing saved one click opens nothing itself, and the picker keeps the usual order", () => {
  const programs = [...ALL];

  expect(defaultEntry(saved(null), programs)).toBeUndefined();
  expect(newTabLabel(saved(null), programs)).toBe("New tab");
  expect(pickerEntries(saved(null), programs).map((e) => e.id)).toEqual([
    "claude",
    "agy",
    "codex",
    "shell",
  ]);
});

test("a saved program that is gone gives way to the first installed of Claude Code, agy, Codex and the shell", () => {
  const first = (...gone: string[]) =>
    defaultEntry(saved("my-tool"), without(...gone))?.id;

  expect(first()).toBe("claude");
  expect(first("claude")).toBe("agy");
  expect(first("claude", "agy")).toBe("codex");
  expect(first("claude", "agy", "codex")).toBe("shell");
  expect(first("claude", "agy", "codex", "powershell")).toBeUndefined();
});

test.each([
  ["claude", "New Claude Code tab"],
  ["agy", "New Antigravity CLI tab"],
  ["codex", "New Codex CLI tab"],
  ["shell", "New shell tab"],
])(
  "with %s saved the label, the picker's first row and the default agree",
  (id, label) => {
    const profiles = saved(id);

    expect(newTabLabel(profiles, ALL)).toBe(label);
    expect(defaultEntry(profiles, ALL)?.id).toBe(id);
    expect(pickerEntries(profiles, ALL)[0]).toEqual(
      defaultEntry(profiles, ALL),
    );
    expect(
      pickerEntries(profiles, ALL)
        .map((e) => e.id)
        .sort(),
    ).toEqual(["agy", "claude", "codex", "shell"]);
  },
);

test("a saved program that is gone falls back, is named, and is back once installed", () => {
  const profiles = saved("codex");

  expect(defaultEntry(profiles, without("codex"))?.id).toBe("claude");
  expect(newTabLabel(profiles, without("codex"))).toBe("New Claude Code tab");
  expect(missingDefault(profiles, without("codex"))).toBe("Codex CLI");
  expect(defaultEntry(profiles, ALL)?.id).toBe("codex");
  expect(missingDefault(profiles, ALL)).toBeUndefined();
  expect(missingDefault(saved("shell"), ALL)).toBeUndefined();
});

test("a program this code has never heard of is offered and can be the default", () => {
  const programs = [...ALL, program("my-tool", "My tool")];

  expect(newTabEntries(saved(null), programs).map((e) => e.label)).toEqual([
    "Claude Code",
    "Antigravity CLI",
    "Codex CLI",
    "My tool",
    "Shell",
  ]);
  expect(newTabLabel(saved("my-tool"), programs)).toBe("New My tool tab");
});

test("the label while programs load does not name a program the saved choice may rule out", () => {
  expect(newTabLabel(saved(null), undefined)).toBe("New tab");
  expect(newTabLabel(saved("agy"), undefined)).toBe("New tab");
  expect(newTabLabel(saved("agy"), without(...ALL.map((p) => p.id)))).toBe(
    "New tab",
  );
});
