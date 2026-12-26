import { afterEach, expect, test, vi } from "vitest";

import {
  button,
  CHOICES,
  cleanup,
  click,
  emit,
  EMPTY,
  field,
  ptyCore,
  renderApp,
  settle,
} from "./harness";
import type { ProgramChoice } from "./pty";

afterEach(cleanup);

const [CLAUDE, POWERSHELL] = CHOICES as [ProgramChoice, ProgramChoice];
const AGY: ProgramChoice = {
  ...CLAUDE,
  id: "agy",
  label: "Antigravity CLI",
  program: null,
  installCommand: "irm agy | iex",
};
const CODEX: ProgramChoice = {
  ...AGY,
  id: "codex",
  label: "Codex CLI",
  installCommand: "irm codex | iex",
};
const NOTHING = [{ ...CLAUDE, program: null }, POWERSHELL, AGY, CODEX];
const AGY_PATH = String.raw`C:\agy\bin\agy.exe`;

function rows(root: HTMLElement): string[] {
  return [...root.querySelectorAll(".install-head")].map((head) =>
    [...head.querySelectorAll("span")]
      .map((s) => s.textContent.trim())
      .join(", "),
  );
}

function rowButton(root: HTMLElement, name: string): HTMLButtonElement {
  const found = [
    ...root.querySelectorAll<HTMLButtonElement>("button.install-head"),
  ].find((b) => b.textContent.startsWith(name));
  if (!found) throw new Error(`no ${name} row`);
  return found;
}

function commands(root: HTMLElement): string[] {
  return [...root.querySelectorAll("pre")].map((p) => p.textContent);
}

test("the install step lists all three programs, with only Claude Code's command open", async () => {
  const root = await renderApp(() => EMPTY, { list_programs: () => NOTHING });

  expect(root.querySelector("h2")?.textContent).toBe(
    "Install the programs you use",
  );
  expect(root.querySelector(".step-lead")?.textContent).toContain(
    "One is enough",
  );
  expect(rows(root)).toEqual([
    "Claude Code, Not installed",
    "Antigravity CLI, Not installed",
    "Codex CLI, Not installed",
  ]);
  expect(commands(root)).toEqual([CLAUDE.installCommand]);
});

test("a missing program's row opens to its command and types it in a shell tab", async () => {
  const pty = ptyCore();
  const writes: unknown[] = [];
  const root = await renderApp(() => EMPTY, {
    ...pty.core,
    list_programs: () => NOTHING,
    pty_write: (args) => {
      writes.push(field(args, "data"));
    },
  });
  rowButton(root, "Claude Code").click();
  rowButton(root, "Codex CLI").click();

  expect(rowButton(root, "Codex CLI").getAttribute("aria-expanded")).toBe(
    "true",
  );
  expect(commands(root)).toEqual(["irm codex | iex"]);
  expect(root.textContent).toContain("Codex CLI isn't installed yet.");

  click(root, "Open in PowerShell");
  await settle();

  expect(pty.spawned).toHaveLength(1);
  expect(field(field(pty.spawned[0], "request"), "program")).toBe(
    POWERSHELL.program,
  );
  // The command is typed once the shell has shown its prompt.
  emit(pty.spawned, 0, [80, 83, 62]);
  await vi.waitFor(() => {
    expect(writes).toHaveLength(1);
  });
  expect(writes).toEqual(["irm codex | iex"]);
});

test("Check again shows an installed program with its path and keeps the open rows", async () => {
  let listed = NOTHING;
  const root = await renderApp(() => EMPTY, { list_programs: () => listed });
  rowButton(root, "Codex CLI").click();
  listed = NOTHING.map((p) =>
    p.id === "agy" ? { ...p, program: AGY_PATH } : p,
  );

  click(root, "Check again");
  await settle();

  expect(rows(root)[1]).toBe(`Antigravity CLI, ${AGY_PATH}, Installed`);
  expect(commands(root)).toEqual([CLAUDE.installCommand, "irm codex | iex"]);
  expect(button(root, "Finish").disabled).toBe(false);
});

test("an Antigravity CLI too old for Cerberus says so and opens to its update command", async () => {
  let update: string | null = "agy update";
  const root = await renderApp(() => EMPTY, {
    list_programs: () => [
      CLAUDE,
      POWERSHELL,
      { ...AGY, program: AGY_PATH },
      CODEX,
    ],
    agy_update: () => update,
  });
  await settle();

  expect(rows(root)[1]).toBe(`Antigravity CLI, ${AGY_PATH}, Too old`);
  expect(commands(root)).toEqual([]);
  rowButton(root, "Antigravity CLI").click();
  expect(commands(root)).toEqual(["agy update"]);
  expect(root.querySelector(".install-body")?.textContent).toContain(
    "too old for Cerberus to follow its chats",
  );

  update = null;
  click(root, "Check again");
  await settle();
  expect(rows(root)[1]).toBe(`Antigravity CLI, ${AGY_PATH}, Installed`);
});
