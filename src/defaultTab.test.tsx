import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import {
  activeTitle,
  button,
  CHOICES,
  cleanup,
  click,
  field,
  open,
  press,
  ptyCore,
  renderApp,
  SAVED,
  settle,
  sidebarTitles,
  openSettings,
} from "./harness";
import type { ProgramChoice } from "./pty";

afterEach(cleanup);

const AGY: ProgramChoice = {
  id: "agy",
  label: "Antigravity CLI",
  program: String.raw`C:\agy\agy.exe`,
  args: [],
  imagePasteKey: null,
  isShell: false,
  installCommand: null,
  installShell: null,
  searched: null,
};

const PROJECTS = [
  { id: 1, name: "alpha", folder: String.raw`C:\code\alpha` },
  { id: 2, name: "beta", folder: String.raw`C:\code\beta` },
  { id: 3, name: "gamma", folder: String.raw`C:\code\gamma` },
];

function savedTab(id: number, projectId: number, title: string) {
  return {
    id,
    projectId,
    parentId: null,
    title,
    program: "claude",
    account: 0,
    cwd: PROJECTS[projectId - 1]?.folder ?? null,
  };
}

async function start(
  profiles: Partial<Profiles> = {},
  programs = [AGY],
  usual = CHOICES,
) {
  const pty = ptyCore();
  let now: Profiles = { ...SAVED, newTabProgram: "claude", ...profiles };
  const chosen: unknown[] = [];
  const root = await renderApp(() => now, {
    ...pty.core,
    list_programs: () => [...usual, ...programs],
    tree_load: () => ({
      tree: {
        projects: PROJECTS,
        tabs: [savedTab(10, 1, "planner"), savedTab(11, 2, "refunds")],
        nextId: 20,
      },
      notice: null,
    }),
    set_new_tab_program: (args) => {
      chosen.push(field(args, "program"));
      now = {
        ...now,
        newTabProgram: field(args, "program") as string | null,
        revision: now.revision + 1,
      };
      return now;
    },
  });
  const spawn = (nth: number) => ({
    program: field(field(pty.spawned[nth], "request"), "program"),
    cwd: field(field(pty.spawned[nth], "request"), "cwd"),
    account: field(pty.spawned[nth], "account"),
  });
  return { root, pty, spawn, chosen };
}

function box(root: HTMLElement): HTMLElement | null {
  return root.querySelector<HTMLElement>(".new-tab");
}

function key(name: string, mods: KeyboardEventInit = {}): void {
  document.activeElement?.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: name,
      bubbles: true,
      cancelable: true,
      ...mods,
    }),
  );
}

const CLAUDE_IN = (cwd: string) => ({
  program: CHOICES[0]?.program,
  cwd,
  account: 1,
});

test("the start page's button opens the default at once, and its arrow the picker", async () => {
  const { root, pty, spawn } = await start();

  click(root, "New tab options");
  await settle();
  expect(box(root)?.getAttribute("aria-label")).toBe("New tab in gamma");
  expect(pty.spawned).toHaveLength(0);
  press("Escape");
  await settle();

  click(root, "New Claude Code tab");
  await settle();
  expect(box(root)).toBeNull();
  expect(pty.spawned).toHaveLength(1);
  expect(spawn(0)).toEqual(CLAUDE_IN(String.raw`C:\code\gamma`));
});

test("a project's + opens the saved default there, and its arrow the picker for it", async () => {
  const { root, pty, spawn } = await start({ newTabProgram: "agy" });
  const plus = button(root, "New Antigravity CLI tab in beta");
  expect(plus.title).toBe("New Antigravity CLI tab (Ctrl+Shift+T)");

  plus.click();
  await settle();
  expect(box(root)).toBeNull();
  expect(spawn(0)).toEqual({
    program: AGY.program,
    cwd: String.raw`C:\code\beta`,
    account: null,
  });

  const arrow = button(root, "New tab options in beta");
  expect(arrow.title).toBe("New tab options (Ctrl+Shift+N)");
  arrow.click();
  await settle();
  expect(box(root)?.getAttribute("aria-label")).toBe("New tab in beta");
  expect(pty.spawned).toHaveLength(1);
});

test("until a program is picked, the button, a + and the shortcut open the picker and start nothing", async () => {
  const { root, pty } = await start({ newTabProgram: null });
  const opened = async (from: () => void) => {
    from();
    await settle();
    const label = box(root)?.getAttribute("aria-label");
    press("Escape");
    await settle();
    return label;
  };

  expect(
    await opened(() => {
      click(root, "New tab");
    }),
  ).toBe("New tab in gamma");
  expect(
    await opened(() => {
      click(root, "New tab in beta");
    }),
  ).toBe("New tab in beta");
  expect(
    await opened(() => {
      press("T", { ctrlKey: true, shiftKey: true });
    }),
  ).toBe("New tab in gamma");
  expect(pty.spawned).toHaveLength(0);

  openSettings(root);
  await settle();
  expect(setting(root).selectedOptions[0]?.text).toBe("Ask every time");
});

test("the shell can be the default, and is the one the Shell button opens", async () => {
  const { root, spawn } = await start({ newTabProgram: "shell" });

  click(root, "New shell tab");
  await settle();

  expect(spawn(0).program).toBe(CHOICES[1]?.program);
  expect(activeTitle(root)).toBe("PowerShell · work");
});

test("the shortcut opens one default tab in the shown tab's project however long it is held", async () => {
  const { root, pty, spawn } = await start();
  await open(root, "refunds");
  const before = pty.spawned.length;

  press("T", { ctrlKey: true, shiftKey: true });
  press("T", { ctrlKey: true, shiftKey: true, repeat: true });
  await settle();

  expect(box(root)).toBeNull();
  expect(pty.spawned).toHaveLength(before + 1);
  expect(spawn(before)).toEqual(CLAUDE_IN(String.raw`C:\code\beta`));
});

test("with no tab shown the shortcut opens in the project the start page's button names", async () => {
  const { root, spawn } = await start();

  press("T", { ctrlKey: true, shiftKey: true });
  await settle();

  expect(spawn(0).cwd).toBe(String.raw`C:\code\gamma`);
  expect(sidebarTitles(root)).toHaveLength(3);
});

test("the picker's shortcut lists the shown tab's project first and opens in another", async () => {
  const { root, pty, spawn } = await start();
  await open(root, "refunds");
  const before = pty.spawned.length;

  press("N", { ctrlKey: true, shiftKey: true });
  await settle();
  const projects = box(root)?.querySelector("select");
  if (!projects) throw new Error("no project list");
  expect([...projects.options].map((o) => o.text)).toEqual([
    "beta",
    "alpha",
    "gamma",
  ]);
  expect(projects.value).toBe("2");
  click(root, "Under refunds");

  projects.value = "1";
  projects.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(box(root)?.getAttribute("aria-label")).toBe("New tab in alpha");
  expect(box(root)?.textContent).toContain("Under planner");
  expect(box(root)?.textContent).not.toContain("Under refunds");
  expect(button(root, "On its own").getAttribute("aria-pressed")).toBe("true");

  projects.focus();
  key("ArrowDown");
  expect(document.activeElement).toBe(projects);
  key("Enter");
  await settle();
  expect(box(root)).toBeNull();
  expect(spawn(before)).toEqual(CLAUDE_IN(String.raw`C:\code\alpha`));
});

test("the picker puts the default first and Up and Down move between the programs", async () => {
  const { root } = await start({ newTabProgram: "agy" });
  press("N", { ctrlKey: true, shiftKey: true });
  await settle();
  const focused = () => document.activeElement?.getAttribute("aria-label");

  expect(focused()).toBe("Antigravity CLI");
  expect(document.activeElement?.textContent).toContain("Enter");
  key("ArrowDown");
  expect(focused()).toBe("Claude Code");
  key("ArrowDown");
  expect(focused()).toBe("Shell");
  key("ArrowDown");
  expect(focused()).toBe("Antigravity CLI");
  key("ArrowUp");
  expect(focused()).toBe("Shell");

  button(root, "work").focus();
  key("ArrowDown");
  expect(focused()).toBe("Antigravity CLI");
  button(root, "work").focus();
  key("ArrowUp");
  expect(focused()).toBe("Shell");
  key("Tab");
  expect(document.activeElement).toBe(box(root)?.querySelector("select"));
});

test("New project opens the picker even with a default saved", async () => {
  const { root, pty } = await start({ newTabProgram: "agy" });

  click(root, "New project");
  await settle();

  expect(box(root)?.getAttribute("aria-label")).toBe("New tab in alpha");
  expect(pty.spawned).toHaveLength(0);
});

function setting(root: HTMLElement): HTMLSelectElement {
  const label = [...root.querySelectorAll("label")].find((l) =>
    l.textContent.startsWith("New tabs open"),
  );
  const select = label?.querySelector("select");
  if (!select) throw new Error("no New tabs open setting");
  return select;
}

test("New tabs open lists what is installed and changes what one click opens", async () => {
  const { root, chosen } = await start({}, [
    AGY,
    { ...AGY, id: "codex", label: "Codex CLI", program: null },
  ]);
  openSettings(root);
  await settle();
  const select = setting(root);
  expect([...select.options].map((o) => o.text)).toEqual([
    "Ask every time",
    "Claude Code",
    "Antigravity CLI",
    "Shell",
  ]);
  expect(select.value).toBe("claude");

  select.value = "agy";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();

  expect(chosen).toEqual(["agy"]);
  expect(button(root, "New Antigravity CLI tab in alpha")).toBeDefined();

  setting(root).value = "";
  setting(root).dispatchEvent(new Event("change", { bubbles: true }));
  await settle();

  expect(chosen).toEqual(["agy", null]);
  expect(button(root, "New tab in alpha")).toBeDefined();
});

test("a saved program shows as not found while no program can be listed, and asking can still be picked", async () => {
  const { root, chosen } = await start({ newTabProgram: "agy" }, [], []);
  openSettings(root);
  await settle();
  const select = setting(root);
  expect(select.selectedOptions[0]?.text).toBe(
    "Your saved program (not found)",
  );

  select.value = "";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();

  expect(chosen).toEqual([null]);
  expect([...setting(root).options].map((o) => o.text)).toEqual([
    "Ask every time",
  ]);
});

test("a default that is not installed is named and leaves the setting alone", async () => {
  const { root, chosen } = await start({ newTabProgram: "agy" }, [
    { ...AGY, program: null },
  ]);
  openSettings(root);
  await settle();

  expect(setting(root).value).toBe("claude");
  expect(root.querySelector(".defaults")?.textContent).toContain(
    "Antigravity CLI isn't installed, so new tabs open Claude Code until it is.",
  );
  expect(chosen).toEqual([]);
});
