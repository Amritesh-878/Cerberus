import { expect, test } from "vitest";

import type { Profiles } from "./accounts";
import {
  finishBlocker,
  nextStep,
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
  newTabProgram: null,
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

test("a skipped setup names what is missing, a program first", () => {
  const none = { ...PROFILES, accounts: [], defaultAccount: null };

  expect(setupGaps(none, [{ ...CLAUDE, program: null }])).toEqual([
    "program",
    "account",
  ]);
  expect(stepFor("program")).toBe("install");
  expect(stepFor("account")).toBe("accounts");
});

test("while programs are still loading no program is reported missing", () => {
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

const CODEX = { ...AGY, id: "codex", label: "Codex CLI" };
const NO_ACCOUNT = { ...PROFILES, accounts: [], defaultAccount: null };
const missing = <T extends object>(choice: T) => ({ ...choice, program: null });

test.each([AGY, CODEX])(
  "with only $label, setup is the install step and finishes with no account",
  (cli) => {
    const only = [missing(CLAUDE), cli];

    expect(stepsFor(only)).toEqual(["install"]);
    expect(nextStep("install", stepsFor(only))).toBeUndefined();
    expect(stepDone("install", NO_ACCOUNT, only)).toBe(true);
    expect(finishBlocker(NO_ACCOUNT, only)).toBeUndefined();
    expect(setupGaps(NO_ACCOUNT, only)).toEqual([]);
  },
);

test("Claude Code beside another AI CLI keeps every step but asks for no account", () => {
  const both = [CLAUDE, AGY];

  expect(stepsFor(both)).toEqual(["install", "accounts", "defaults"]);
  expect(finishBlocker(NO_ACCOUNT, both)).toBeUndefined();
  expect(setupGaps(NO_ACCOUNT, both)).toEqual([]);
});

test("with no AI CLI at all, setup keeps every step and asks for a program", () => {
  const none = [CLAUDE, AGY, CODEX].map(missing);

  expect(stepsFor(none)).toEqual(["install", "accounts", "defaults"]);
  expect(stepDone("install", NO_ACCOUNT, none)).toBe(false);
  expect(finishBlocker(NO_ACCOUNT, none)).toBe("Install a program first.");
  expect(finishBlocker(NO_ACCOUNT, [CLAUDE])).toBe("Add an account first.");
});
