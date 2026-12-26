import { afterEach, expect, test } from "vitest";

import type { Account, Profiles } from "./accounts";
import {
  activeTitle,
  button,
  CHOICES,
  cleanup,
  click,
  EMPTY,
  field,
  press,
  ptyCore,
  renderApp,
  SAVED,
  pressAndRelease,
  settle,
  settled,
  sidebarTitles,
  openSettings,
} from "./harness";

afterEach(cleanup);

test("a first run with no accounts opens the walkthrough", async () => {
  const root = await renderApp(() => EMPTY, {
    list_programs: () =>
      CHOICES.map((c) => (c.id === "claude" ? { ...c, program: null } : c)),
  });

  expect(root.querySelector("h1")?.textContent).toBe("Set up Cerberus");
  expect(root.textContent).toContain("Claude Code isn't installed yet");
});

test("the install step shows the command and shell the core reports", async () => {
  const root = await renderApp(() => EMPTY, {
    list_programs: () => [
      {
        ...CHOICES[0],
        program: null,
        installCommand: "curl -fsSL x | bash",
        installShell: null,
      },
      { ...CHOICES[1], id: "zsh", label: "zsh", program: "/bin/zsh" },
    ],
  });

  expect(root.textContent).toContain("run this in zsh:");
  expect(root.querySelector("pre")?.textContent).toBe("curl -fsSL x | bash");
  const open = Array.from(root.querySelectorAll("button")).find(
    (b) => b.textContent === "Open in zsh",
  );
  expect(open?.disabled).toBe(false);
});

const AGY_ONLY = [
  {
    ...CHOICES[0],
    program: null,
    installCommand: "curl -fsSL x | bash",
    installShell: null,
    searched: "Looked on PATH and in ~/.local/bin.",
  },
  { ...CHOICES[1], id: "fish", label: "fish", program: "/usr/bin/fish" },
  {
    ...CHOICES[0],
    id: "agy",
    label: "Antigravity CLI",
    program: "/usr/bin/agy",
    imagePasteKey: null,
    installCommand: null,
  },
];

test("with only Antigravity CLI, setup is one step that finishes without an account", async () => {
  const root = await renderApp(() => EMPTY, { list_programs: () => AGY_ONLY });

  expect(
    [...root.querySelectorAll(".steps .step-name")].map((s) => s.textContent),
  ).toEqual(["Install"]);
  expect(root.textContent).toContain(
    "Antigravity CLI is installed, so tabs can run it now. Accounts are only for Claude Code: Antigravity CLI signs in by itself, in its own tab.",
  );
  expect(root.textContent).toContain("Looked on PATH and in ~/.local/bin.");
  expect(root.textContent).not.toContain("Next");
  expect(button(root, "Finish").disabled).toBe(false);
});

const GIT_BASH = {
  ...CHOICES[1],
  id: "git-bash",
  label: "Git Bash",
  program: String.raw`C:\Git\bin\bash.exe`,
};

function installPrograms(powershell: string | null) {
  return [
    { ...CHOICES[0], program: null },
    { ...CHOICES[1], program: powershell },
    GIT_BASH,
  ];
}

function openButton(root: HTMLElement) {
  return Array.from(root.querySelectorAll("button")).find((b) =>
    b.textContent.startsWith("Open in"),
  );
}

test("on Windows the install step waits for PowerShell, whatever shell is saved", async () => {
  const root = await renderApp(() => ({ ...EMPTY, shell: "git-bash" }), {
    list_programs: () => installPrograms(null),
  });

  expect(root.textContent).toContain("run this in PowerShell:");
  expect(openButton(root)?.textContent).toBe("Open in PowerShell");
  expect(openButton(root)?.disabled).toBe(true);
});

test("on Windows the install step opens PowerShell over a saved Git Bash", async () => {
  const root = await renderApp(() => ({ ...EMPTY, shell: "git-bash" }), {
    list_programs: () => installPrograms(String.raw`C:\ps\powershell.exe`),
  });

  expect(openButton(root)?.textContent).toBe("Open in PowerShell");
  expect(openButton(root)?.disabled).toBe(false);
});

test("the install step says why it shows no command when programs cannot be listed", async () => {
  const root = await renderApp(() => EMPTY, {
    list_programs: () => {
      throw new Error("no PATH");
    },
  });

  expect(root.textContent).toContain("Could not list programs: Error: no PATH");
  expect(root.textContent).toContain("Check again");
});

test("the walkthrough's last step waits for an account before it can finish", async () => {
  const root = await renderApp(() => EMPTY);

  click(root, "Next");
  click(root, "Next");
  await settled();

  expect(root.querySelector(".defaults")?.textContent).toContain(
    "No accounts yet.",
  );
  expect(button(root, "Finish").disabled).toBe(true);
});

test("the walkthrough's last step asks only which account new tabs use", async () => {
  const fake = accountsCore(EMPTY);
  const root = await renderApp(fake.profiles, fake.core);
  click(root, "Next");
  await settle();
  click(root, "Import");
  await settle();

  click(root, "Next");
  await settled();

  expect(button(root, "Finish").disabled).toBe(false);
  const section = root.querySelector(".defaults");
  expect(section?.textContent).toContain("New tabs use");
  expect(section?.querySelectorAll("select, input")).toHaveLength(1);
});

test("the accounts screen says when typing claude in a shell tab won't have messages, and why", async () => {
  const root = await renderApp(() => SAVED, {
    wrapper_failure: () =>
      String.raw`cerberus-cli.exe or cerberus.com is not in C:\Cerberus`,
  });

  openSettings(root);
  await settled();
  await settled();

  expect(root.querySelector(".setting-warning")?.textContent).toBe(
    String.raw`Typing claude in a shell tab won't have messages: cerberus-cli.exe or cerberus.com is not in C:\Cerberus`,
  );
});

test("the accounts screen says nothing about shell tabs when the wrapper is in place", async () => {
  const root = await renderApp(() => SAVED);

  openSettings(root);
  await settled();
  await settled();

  expect(root.querySelector(".setting-warning")).toBeNull();
});

test("the accounts screen sets where the folder picker opens", async () => {
  let saved: Profiles = SAVED;
  const root = await renderApp(() => saved, {
    "plugin:dialog|open": () => String.raw`C:\code`,
    set_start_folder: () => {
      saved = { ...SAVED, startFolder: String.raw`C:\code` };
      return saved;
    },
  });

  openSettings(root);
  await settled();
  expect(root.querySelector(".start-folder")?.textContent).toContain(
    "the last folder picked",
  );

  root.querySelector<HTMLButtonElement>(".start-folder button")?.click();
  await settled();
  await settled();

  expect(root.querySelector(".start-folder")?.textContent).toContain(
    String.raw`C:\code`,
  );
});

test("a default account saved after leaving the accounts screen reaches the new tab box", async () => {
  let finishSave: (() => void) | undefined;
  const root = await renderApp(() => SAVED, {
    ...ptyCore().core,
    set_default_account: () =>
      new Promise<Profiles>((resolve) => {
        finishSave = () => {
          resolve({ ...SAVED, defaultAccount: 0 });
        };
      }),
  });
  openSettings(root);
  await settled();

  const picker =
    root.querySelectorAll<HTMLSelectElement>(".defaults select")[1];
  if (!picker) throw new Error("no account picker");
  picker.value = "0";
  picker.dispatchEvent(new Event("change", { bubbles: true }));
  click(root, "Done");
  await settled();
  finishSave?.();
  await settled();
  await newProject(root);

  expect(pressedAccount(root)).toBe("personal");
});

async function newProject(root: HTMLElement): Promise<void> {
  click(root, "New project");
  await settle();
}

function newTabBox(root: HTMLElement): Element {
  const box = root.querySelector(".new-tab");
  if (!box) throw new Error("no new tab box");
  return box;
}

function pressedAccount(root: HTMLElement): string | undefined {
  return newTabBox(root)
    .querySelector('.choices button[aria-pressed="true"]')
    ?.textContent.trim();
}

async function openTabs(
  root: HTMLElement,
  programs: ("Claude Code" | "Shell")[],
  under?: string,
): Promise<void> {
  for (const program of programs) {
    root.querySelector<HTMLButtonElement>("[data-new-tab]")?.click();
    await settle();
    if (under) click(newTabBox(root), `Under ${under}`);
    click(newTabBox(root), program);
    await settle();
  }
}

// A project's first tab, opened from the box that New project shows.
async function firstTab(
  root: HTMLElement,
  program: "Claude Code" | "Shell",
): Promise<void> {
  await newProject(root);
  click(newTabBox(root), program);
  await settle();
}

test("a new tab starts in its project's folder under the account picked", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, pty.core);
  await newProject(root);

  click(newTabBox(root), "personal");
  click(newTabBox(root), "Shell");
  await settle();

  expect(pty.spawned).toHaveLength(1);
  expect(field(pty.spawned[0], "account")).toBe(0);
  expect(field(field(pty.spawned[0], "request"), "cwd")).toBe(
    String.raw`C:\code\alpha`,
  );
  expect(activeTitle(root)).toBe("PowerShell · personal");
});

test("Antigravity CLI and Codex CLI are listed only when installed, and open in the folder with no account", async () => {
  const pty = ptyCore();
  const other = (id: string, label: string, program: string | null) => ({
    ...CHOICES[0],
    id,
    label,
    program,
    imagePasteKey: null,
    installCommand: null,
    installShell: null,
  });
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    list_programs: () => [
      ...CHOICES,
      other("agy", "Antigravity CLI", String.raw`C:\npm\agy.cmd`),
      other("codex", "Codex CLI", null),
    ],
  });
  await newProject(root);

  expect(newTabBox(root).textContent).toContain("Antigravity CLI");
  expect(newTabBox(root).textContent).not.toContain("Codex CLI");

  click(newTabBox(root), "work");
  click(newTabBox(root), "Antigravity CLI");
  await settle();

  expect(pty.spawned).toHaveLength(1);
  expect(field(pty.spawned[0], "account")).toBeNull();
  const request = field(pty.spawned[0], "request");
  expect(field(request, "program")).toBe(String.raw`C:\npm\agy.cmd`);
  expect(field(request, "cwd")).toBe(String.raw`C:\code\alpha`);
  expect(activeTitle(root)).toBe("Antigravity CLI");
  expect(root.querySelector(".tab-row .icon-agy")).not.toBeNull();
});

test("a coder sub-tab lists under its planner", async () => {
  const root = await renderApp(() => SAVED, ptyCore().core);
  await firstTab(root, "Claude Code");

  await openTabs(root, ["Claude Code"], "Claude Code · work");

  expect(sidebarTitles(root)).toEqual([
    "Claude Code · work",
    "  Claude Code · work",
  ]);
  expect(
    root
      .querySelector(".tab-row:not(.sub) [title^='Account: work']")
      ?.querySelector(".badge .icon-claude"),
  ).toBeInstanceOf(Element);
});

test("switching tabs keeps every terminal mounted", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, pty.core);
  await firstTab(root, "Shell");
  await openTabs(root, ["Shell", "Shell"]);

  root.querySelector<HTMLButtonElement>(".tab-row .tab-select")?.click();
  await settle();

  expect(root.querySelectorAll(".tab-view")).toHaveLength(3);
  expect(root.querySelectorAll(".tab-view.shown")).toHaveLength(1);
  expect(pty.spawned).toHaveLength(3);
  expect(pty.killed).toEqual([]);
});

test("closing a tab ends only its own session and shows the next tab", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, pty.core);
  await firstTab(root, "Shell");
  await openTabs(root, ["Claude Code"]);
  const shellRow = root.querySelector(".tab-row");
  if (!shellRow) throw new Error("no tab row");

  click(shellRow, "Close PowerShell · work");
  await settle();

  expect(pty.killed).toEqual([1]);
  expect(sidebarTitles(root)).toEqual(["Claude Code · work"]);
  expect(activeTitle(root)).toBe("Claude Code · work");
});

test("Ctrl+Tab and Ctrl+Shift+Tab step through the tabs and wrap", async () => {
  const root = await renderApp(() => SAVED, ptyCore().core);
  await firstTab(root, "Shell");
  await openTabs(root, ["Claude Code"]);

  press("Tab", { ctrlKey: true });
  await settle();
  expect(activeTitle(root)).toBe("PowerShell · work");

  press("Tab", { ctrlKey: true, shiftKey: true });
  await settle();
  expect(activeTitle(root)).toBe("Claude Code · work");
});

test("a tab renamed in the sidebar keeps its terminal", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, pty.core);
  await firstTab(root, "Shell");

  root
    .querySelector(".tab-select")
    ?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  await settle();
  const input = root.querySelector<HTMLInputElement>(".rename");
  if (!input) throw new Error("no rename field");
  input.value = "Build";
  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
  );
  await settle();

  expect(sidebarTitles(root)).toEqual(["Build"]);
  expect(pty.spawned).toHaveLength(1);
  expect(pty.killed).toEqual([]);
});

// A core that keeps one list, raises the revision on every save and can hold an import's reply.
function accountsCore(start: Profiles) {
  let saved = start;
  let holdNextAdd = false;
  const held: (() => void)[] = [];
  const save = (accounts: Account[]) => {
    saved = { ...saved, accounts, revision: saved.revision + 1 };
    // Replies cross IPC as JSON, so every reply holds new objects.
    return structuredClone(saved);
  };
  return {
    profiles: () => saved,
    holdNextAdd: () => {
      holdNextAdd = true;
    },
    release: () => {
      held.splice(0).forEach((reply) => {
        reply();
      });
    },
    core: {
      detect_accounts: () =>
        saved.accounts.some((a) => a.id === 7)
          ? []
          : [{ name: "acc2", configDir: String.raw`C:\h\.claude-acc2` }],
      rename_account: (args: unknown) =>
        save(
          saved.accounts.map((a) =>
            a.id === field(args, "id")
              ? { ...a, name: String(field(args, "name")) }
              : a,
          ),
        ),
      add_account: (args: unknown) => {
        const reply = save([
          ...saved.accounts,
          {
            id: 7,
            name: String(field(args, "name")),
            configDir: String(field(args, "configDir")),
          },
        ]);
        if (!holdNextAdd) return reply;
        holdNextAdd = false;
        return new Promise<Profiles>((resolve) => {
          held.push(() => {
            resolve(reply);
          });
        });
      },
    },
  };
}

const ONE_SAVED: Profiles = { ...SAVED, accounts: SAVED.accounts.slice(0, 1) };

function renameField(root: HTMLElement): HTMLInputElement {
  const input = root.querySelector<HTMLInputElement>(
    '.accounts input[name="name"]',
  );
  if (!input) throw new Error("no rename field");
  return input;
}

function type(input: HTMLInputElement, value: string): void {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

function accountNames(root: HTMLElement): (string | null)[] {
  return [...root.querySelectorAll(".accounts li strong")].map(
    (s) => s.textContent,
  );
}

test("an import's late reply never undoes a rename saved after it", async () => {
  const fake = accountsCore(ONE_SAVED);
  const root = await renderApp(fake.profiles, fake.core);
  openSettings(root);
  await settled();
  fake.holdNextAdd();

  click(root, "Import");
  await settled();
  click(root, "Rename");
  type(renameField(root), "Main Acc");
  renameField(root).closest("form")?.requestSubmit();
  await settled();
  await settled();
  fake.release();
  await settled();
  await settled();

  expect(accountNames(root)).toEqual(["Main Acc", "acc2"]);
});

test("an open rename keeps what was typed when an import lands", async () => {
  const fake = accountsCore(ONE_SAVED);
  const root = await renderApp(fake.profiles, fake.core);
  openSettings(root);
  await settled();

  click(root, "Rename");
  type(renameField(root), "Main Acc");
  click(root, "Import");
  await settled();
  await settled();

  expect(renameField(root).value).toBe("Main Acc");
});

test("the new tab box offers Claude Code and one Shell button, with no paths", async () => {
  const root = await renderApp(() => SAVED, ptyCore().core);
  await newProject(root);

  const box = newTabBox(root);
  expect(
    [...box.querySelectorAll(".menu-item")].map((b) =>
      b.querySelector(".menu-text")?.textContent.trim(),
    ),
  ).toEqual(["Claude Code", "Shell"]);
  expect(box.textContent).not.toContain(".exe");
});

test("the new tab box preselects the default account and shows its details", async () => {
  const root = await renderApp(() => SAVED, ptyCore().core);
  await newProject(root);

  expect(pressedAccount(root)).toBe("work");
  expect(
    newTabBox(root)
      .querySelector('.choices button[aria-pressed="true"]')
      ?.getAttribute("title"),
  ).toBe("user@example.com · Pro");
});

function menuTexts(box: Element): (string | undefined)[] {
  return [...box.querySelectorAll(".menu-item")].map((b) =>
    b.querySelector(".menu-text")?.textContent.trim(),
  );
}

test("without Claude Code the menu offers the shell first and says where it looked and how to install it", async () => {
  const root = await renderApp(() => SAVED, {
    ...ptyCore().core,
    list_programs: () =>
      CHOICES.map((c) =>
        c.id === "claude"
          ? { ...c, program: null, searched: "Looked on PATH." }
          : c,
      ),
  });
  await newProject(root);
  const box = newTabBox(root);

  expect(menuTexts(box)).toEqual(["Shell"]);
  expect(document.activeElement?.textContent).toContain("Shell");
  expect(box.textContent).toContain(
    "Claude Code isn't installed. Looked on PATH.",
  );
  expect(box.querySelector(".menu-command")?.textContent).toBe(
    "irm https://claude.ai/install.ps1 | iex",
  );
  expect(box.textContent).toContain("in PowerShell.");
});

test("an Antigravity CLI user gets it first in the menu, with the Enter key, and Claude Code below", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    list_programs: () => AGY_ONLY,
  });
  await newProject(root);
  const box = newTabBox(root);

  expect(menuTexts(box)).toEqual(["Antigravity CLI", "Shell"]);
  expect(
    box.querySelector(".menu-item .menu-key")?.parentElement?.textContent,
  ).toContain("Antigravity CLI");
  expect(document.activeElement?.textContent).toContain("Antigravity CLI");
  const note = box.querySelector(".menu-note-line");
  expect(note?.previousElementSibling?.classList.contains("menu-item")).toBe(
    true,
  );
  expect(note?.textContent).toContain("Claude Code isn't installed.");
  expect(box.textContent).toContain("in a shell.");

  const focused = document.activeElement;
  expect(focused).toBeInstanceOf(HTMLButtonElement);
  if (focused instanceof HTMLButtonElement) focused.click();
  await settle();
  expect(field(field(pty.spawned[0], "request"), "program")).toBe(
    "/usr/bin/agy",
  );
});

test("signing in from the walkthrough returns to the same step", async () => {
  const fake = accountsCore(EMPTY);
  const root = await renderApp(fake.profiles, {
    ...fake.core,
    ...ptyCore().core,
    account_status: () => ({ state: "loggedOut", summary: "signed out" }),
  });
  click(root, "Next");
  await settle();
  click(root, "Import");
  await settle();

  click(root, "Sign in");
  await settle();
  expect(root.querySelector(".sign-in-bar")).not.toBeNull();
  click(root, "Done");
  await settle();

  expect(root.querySelector(".steps .current")?.textContent).toBe("Accounts");
});

// Two projects, alpha with a shell and a Claude Code tab (sessions 1 and 2), beta with a shell (3).
async function twoProjects(root: HTMLElement): Promise<void> {
  await firstTab(root, "Shell");
  await openTabs(root, ["Claude Code"]);
  await firstTab(root, "Shell");
}

function folders(): Record<string, () => string> {
  const picks = [String.raw`C:\code\alpha`, String.raw`C:\code\beta`];
  return { "plugin:dialog|open": () => picks.shift() ?? "" };
}

function projectNames(root: HTMLElement): string[] {
  return [...root.querySelectorAll(".project-name span")].map(
    (s) => s.textContent,
  );
}

test("a project is renamed from its row", async () => {
  const root = await renderApp(() => SAVED, ptyCore().core);
  await firstTab(root, "Shell");

  root
    .querySelector(".project-name")
    ?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  await settle();
  const input = root.querySelector<HTMLInputElement>(
    '.rename[aria-label="Project name"]',
  );
  if (!input) throw new Error("no project name field");
  input.value = "Alpha app";
  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
  );
  await settle();

  expect(projectNames(root)).toEqual(["Alpha app"]);
});

test("removing a project with tabs asks first, and Cancel keeps it", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, { ...pty.core, ...folders() });
  await twoProjects(root);

  click(root, "Remove alpha");
  await settle();
  expect(root.querySelector(".confirm")?.textContent).toContain(
    "Close 2 tabs and remove alpha? The folder stays.",
  );
  click(root, "Cancel");
  await settle();

  expect(projectNames(root)).toEqual(["alpha", "beta"]);
  expect(pty.killed).toEqual([]);
});

test("removing a project ends only its own tabs' sessions", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, { ...pty.core, ...folders() });
  await twoProjects(root);

  click(root, "Remove alpha");
  await settle();
  click(root.querySelector(".confirm") ?? root, "Remove");
  await settle();

  expect(projectNames(root)).toEqual(["beta"]);
  expect([...pty.killed].sort()).toEqual([1, 2]);
  expect(sidebarTitles(root)).toEqual(["PowerShell · work"]);
});

test("a project with no tabs is removed without asking", async () => {
  const root = await renderApp(() => SAVED, ptyCore().core);
  await newProject(root);
  click(root, "New tab options in alpha");
  await settle();
  const backdrop = root.querySelector(".popover-backdrop") ?? root;
  pressAndRelease(backdrop, backdrop);
  await settle();

  click(root, "Remove alpha");
  await settle();

  expect(root.querySelector(".confirm")).toBeNull();
  expect(projectNames(root)).toEqual([]);
});

test("an unreadable accounts file offers to start fresh", async () => {
  const root = await renderApp(
    () => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with this object
      throw {
        reason: "the accounts file is not valid",
        help: "Start fresh to set up your accounts again.",
        startFresh: true,
      };
    },
    { reset_profiles: () => EMPTY },
  );

  expect(root.textContent).toContain("the accounts file is not valid");
  const startFresh = [...root.querySelectorAll("button")].find(
    (b) => b.textContent === "Start fresh",
  );
  startFresh?.click();
  await settled();
  await settled();

  expect(root.querySelector("h1")?.textContent).toBe("Set up Cerberus");
});

test("a newer version's accounts file offers no fresh start, and Try again reads it once more", async () => {
  let reads = 0;
  const root = await renderApp(() => {
    reads += 1;
    if (reads > 1) return SAVED;
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with this object
    throw {
      reason: "the accounts file is version 4, which this app does not know",
      help: "A newer Cerberus wrote it. Install the newest version.",
      startFresh: false,
    };
  });

  expect(root.textContent).toContain("version 4");
  expect(root.textContent).toContain("Install the newest version.");
  expect(() => button(root, "Start fresh")).toThrow();
  click(root, "Try again");
  await settled();
  await settled();

  expect(root.querySelector(".app")).not.toBeNull();
});

test("the sidebar edge resizes the sidebar and saves the width with the prefs", async () => {
  const widths: unknown[] = [];
  const root = await renderApp(() => ({ ...SAVED, sidebarWidth: 300 }), {
    set_sidebar_width: (args: unknown) => {
      widths.push(field(args, "width"));
      return { ...SAVED, sidebarWidth: field(args, "width") };
    },
  });
  const app = root.querySelector<HTMLElement>(".app");
  const edge = root.querySelector(".sidebar-edge");
  expect(app?.style.getPropertyValue("--sidebar-width")).toBe("300px");

  edge?.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
  );
  await settle();
  expect(app?.style.getPropertyValue("--sidebar-width")).toBe("316px");

  edge?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  await settle();

  expect(widths).toEqual([316, 248]);
  expect(app?.style.getPropertyValue("--sidebar-width")).toBe("248px");
});

function stepRight(root: HTMLElement): void {
  root
    .querySelector(".sidebar-edge")
    ?.dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
    );
}

test("width saves go one at a time, and only the latest waits", async () => {
  const widths: unknown[] = [];
  const replies: (() => void)[] = [];
  const root = await renderApp(() => ({ ...SAVED, sidebarWidth: 300 }), {
    set_sidebar_width: (args: unknown) => {
      widths.push(field(args, "width"));
      return new Promise((resolve) => {
        replies.push(() => {
          resolve({ ...SAVED, sidebarWidth: field(args, "width") });
        });
      });
    },
  });

  stepRight(root);
  stepRight(root);
  stepRight(root);
  await settle();
  expect(widths).toEqual([316]);

  replies.shift()?.();
  await settle();
  expect(widths).toEqual([316, 348]);
  replies.shift()?.();
  await settle();
  expect(widths).toEqual([316, 348]);
});

test("a width that could not be saved says so and falls back to the saved one", async () => {
  const root = await renderApp(() => ({ ...SAVED, sidebarWidth: 300 }), {
    set_sidebar_width: () => {
      throw new Error("disk full (fake)");
    },
  });

  stepRight(root);
  await settle();

  expect(root.querySelector(".save-error")?.textContent).toBe(
    "Sidebar width not saved",
  );
  expect(
    root
      .querySelector<HTMLElement>(".app")
      ?.style.getPropertyValue("--sidebar-width"),
  ).toBe("300px");
});

test("a newer width still saves after an earlier save fails", async () => {
  const widths: unknown[] = [];
  const replies: ((ok: boolean) => void)[] = [];
  const root = await renderApp(() => ({ ...SAVED, sidebarWidth: 300 }), {
    set_sidebar_width: (args: unknown) => {
      widths.push(field(args, "width"));
      return new Promise((resolve, reject) => {
        replies.push((ok) => {
          if (ok) resolve({ ...SAVED, sidebarWidth: field(args, "width") });
          else reject(new Error("busy (fake)"));
        });
      });
    },
  });

  stepRight(root);
  stepRight(root);
  await settle();
  replies.shift()?.(false);
  await settle();
  expect(widths).toEqual([316, 332]);

  replies.shift()?.(true);
  await settle();
  expect(root.querySelector(".save-error")).toBeNull();
  expect(
    root
      .querySelector<HTMLElement>(".app")
      ?.style.getPropertyValue("--sidebar-width"),
  ).toBe("332px");
});
