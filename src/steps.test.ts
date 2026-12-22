import { expect, test } from "vitest";

import type { Profiles } from "./accounts";
import {
  finishBlocker,
  newTabLabel,
  nextStep,
  otherCliOnly,
  previousStep,
  setupGaps,
  stepDone,
  stepsFor,
  stepFor,
} from "./steps";

const PROFILES: Profiles = {
  accounts: [{ id: 0, name: "personal", configDir: String.raw`C:\h\.claude` }],
  defaultAccount: 0,
  shell: null,
  startFolder: null,
  sidebarWidth: null,
  splitShare: null,
  sidebarCollapsed: false,
  panel: {
    open: false,
    width: null,
    collapsed: [],
    expanded: [],
    favourites: {},
  },
  alerts: true,
  checkUpdates: false,
  suggestions: true,
  messages: true,
  live: true,
  warnAt: 85,
  retired: [],
  setup: null,
  revision: 0,
};

test("steps run install, accounts, defaults", () => {
  expect(nextStep("install")).toBe("accounts");
  expect(nextStep("accounts")).toBe("defaults");
  expect(nextStep("defaults")).toBeUndefined();
  expect(previousStep("defaults")).toBe("accounts");
  expect(previousStep("install")).toBeUndefined();
});

test("finish is allowed once an account exists", () => {
  expect(finishBlocker(PROFILES)).toBeUndefined();
});

test("finish needs at least one account", () => {
  const none = { ...PROFILES, accounts: [], defaultAccount: null };

  expect(finishBlocker(none)).toBe("Add an account first.");
});

const CLAUDE = {
  id: "claude",
  label: "Claude Code",
  program: String.raw`C:\bin\claude.exe`,
  args: [],
  imagePasteKey: null,
  isShell: false,
  installCommand: null,
  installShell: null,
  searched: null,
};

test("a finished setup leaves nothing for the start page to say", () => {
  expect(setupGaps(PROFILES, [CLAUDE])).toEqual([]);
});

test("a skipped setup names what is missing, Claude Code first", () => {
  const none = { ...PROFILES, accounts: [], defaultAccount: null };

  expect(setupGaps(none, [{ ...CLAUDE, program: null }])).toEqual([
    "claude",
    "account",
  ]);
  expect(stepFor("claude")).toBe("install");
  expect(stepFor("account")).toBe("accounts");
});

test("while programs are still loading Claude Code is not reported missing", () => {
  expect(setupGaps(PROFILES, undefined)).toEqual([]);
});

test("a step shows done once what it sets up exists", () => {
  const none = { ...PROFILES, accounts: [], defaultAccount: null };

  expect(stepDone("install", PROFILES, [CLAUDE])).toBe(true);
  expect(stepDone("accounts", none, [CLAUDE])).toBe(false);
  expect(stepDone("defaults", PROFILES, [CLAUDE])).toBe(false);
});

const AGY = {
  ...CLAUDE,
  id: "agy",
  label: "Antigravity CLI",
  program: "/usr/bin/agy",
};

test("with only another AI CLI, setup is the install step and finishes with no account", () => {
  const none = { ...PROFILES, accounts: [], defaultAccount: null };
  const agyOnly = [{ ...CLAUDE, program: null }, AGY];

  expect(otherCliOnly(agyOnly)?.label).toBe("Antigravity CLI");
  expect(stepsFor(agyOnly)).toEqual(["install"]);
  expect(nextStep("install", stepsFor(agyOnly))).toBeUndefined();
  expect(finishBlocker(none, agyOnly)).toBeUndefined();
  expect(setupGaps(none, agyOnly)).toEqual([]);
});

test("with Claude Code installed, or no AI CLI at all, setup keeps every step", () => {
  const none = { ...PROFILES, accounts: [], defaultAccount: null };
  const neither = [
    { ...CLAUDE, program: null },
    { ...AGY, program: null },
  ];

  expect(otherCliOnly([CLAUDE, AGY])).toBeUndefined();
  expect(stepsFor([CLAUDE, AGY])).toEqual(["install", "accounts", "defaults"]);
  expect(otherCliOnly(neither)).toBeUndefined();
  expect(finishBlocker(none, neither)).toBe("Add an account first.");
  expect(otherCliOnly(undefined)).toBeUndefined();
});

test("the start page's main button names the program the menu puts first", () => {
  expect(newTabLabel(undefined)).toBe("New Claude Code tab");
  expect(newTabLabel([CLAUDE, AGY])).toBe("New Claude Code tab");
  expect(newTabLabel([{ ...CLAUDE, program: null }, AGY])).toBe(
    "New Antigravity CLI tab",
  );
  expect(newTabLabel([{ ...CLAUDE, program: null }])).toBe("New tab");
});
