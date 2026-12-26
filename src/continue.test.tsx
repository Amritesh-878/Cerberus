import { afterEach, expect, test } from "vitest";

import { resetText } from "./board";
import {
  activeTitle,
  cleanup,
  click,
  emit,
  field,
  press,
  pressAndRelease,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import type { SavedTree } from "./saved";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\alpha`;

/** One project with a Claude tab and a shell, both on "work" (account 1). */
const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    {
      id: 2,
      projectId: 1,
      parentId: null,
      title: "Claude Code · work",
      program: "claude",
      cwd: FOLDER,
      account: 1,
    },
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "shell",
      program: "powershell",
      cwd: FOLDER,
      account: 1,
    },
  ],
  nextId: 4,
};

interface Options {
  fails?: string;
  signedOut?: number[];
}

function core(options: Options = {}) {
  const pty = ptyCore();
  const continued: unknown[] = [];
  return {
    pty,
    continued,
    core: {
      ...pty.core,
      tree_load: () => ({ tree: TREE, notice: null }),
      account_status: (args: unknown) =>
        options.signedOut?.includes(field(args, "id") as number)
          ? { state: "loggedOut", summary: "signed out" }
          : { state: "loggedIn", summary: "user@example.com · Pro" },
      continue_on_account: (args: unknown) => {
        continued.push(args);
        if (options.fails) throw new Error(options.fails);
      },
    },
  };
}

function row(root: HTMLElement, title: string): HTMLElement {
  const found = [...root.querySelectorAll<HTMLElement>(".tab-row")].find(
    (r) => r.querySelector(".tab-title")?.textContent === title,
  );
  if (!found) throw new Error(`no ${title} row`);
  return found;
}

async function openMenu(root: HTMLElement, title: string): Promise<void> {
  row(root, title).dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
}

function menuItems(root: HTMLElement): string[] {
  return [
    ...root.querySelectorAll<HTMLButtonElement>(".tab-menu [role=menuitem]"),
  ].map((b) => `${b.textContent.trim()}${b.disabled ? " (off)" : ""}`);
}

async function open(root: HTMLElement, title: string): Promise<void> {
  row(root, title).querySelector<HTMLButtonElement>(".tab-select")?.click();
  await settle();
}

test("a Claude tab's menu offers the other accounts, and a signed-out one cannot be picked", async () => {
  const app = core({ signedOut: [2] });
  const root = await renderApp(
    () => ({
      ...SAVED,
      accounts: [
        ...SAVED.accounts,
        { id: 2, name: "spare", configDir: String.raw`C:\h\.claude-spare` },
      ],
    }),
    app.core,
  );

  await openMenu(root, "Claude Code · work");

  expect(menuItems(root)).toEqual([
    "Move to personal…",
    "Move to spare…signed out (off)",
    "Accounts",
  ]);
});

test("a shell row opens no menu", async () => {
  const root = await renderApp(() => SAVED, core().core);

  await openMenu(root, "shell");

  expect(root.querySelector(".tab-menu")).toBeNull();
});

test("a tab that is not running moves at once and resumes on the new account", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);

  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();

  expect(app.continued).toEqual([{ tab: 2, account: 0 }]);
  expect(activeTitle(root)).toBe("Claude Code · personal");
  expect(app.pty.spawned).toHaveLength(1);
  expect(field(app.pty.spawned[0], "account")).toBe(0);
  expect(field(app.pty.spawned[0], "tab")).toBe(2);
});

test("a running chat asks first, and Cancel leaves it alone", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "Claude Code · work");

  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();
  expect(root.querySelector(".menu-confirm")?.textContent).toContain(
    "Move this chat to personal?",
  );
  // The move ends what the chat left running, so the confirm says so before it happens.
  expect(
    root
      .querySelector(".menu-confirm-note")
      ?.textContent.replace(/\s+/g, " ")
      .trim(),
  ).toBe("Stops anything it started. A service keeps a server running.");
  click(root.querySelector(".menu-confirm") ?? root, "Cancel");
  await settle();

  expect(app.continued).toEqual([]);
  expect(app.pty.killed).toEqual([]);
});

/** The confirm for moving work's chat to personal, with each account in the organization given. */
async function moveConfirm(organizations: number[]): Promise<string> {
  const app = core();
  const root = await renderApp(() => SAVED, {
    ...app.core,
    account_logins: () =>
      SAVED.accounts.map((a, at) => ({
        id: a.id,
        sameAs: null,
        organization: organizations[at] ?? null,
      })),
  });
  await open(root, "Claude Code · work");
  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();
  return root.querySelector(".menu-confirm")?.textContent ?? "";
}

test("a move to another organization says Claude rereads the chat", async () => {
  expect(await moveConfirm([0, 1])).toContain(
    "Other organization: Claude rereads the chat, so it starts slower.",
  );
});

test("a tab that isn't running still asks before a move to another organization", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, {
    ...app.core,
    account_logins: () => [
      { id: 0, sameAs: null, organization: 0 },
      { id: 1, sameAs: null, organization: 1 },
    ],
  });

  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();

  expect(app.continued).toEqual([]);
  const confirm = root.querySelector(".menu-confirm")?.textContent ?? "";
  expect(confirm).toContain("Other organization");
  expect(confirm).not.toContain("Stops anything it started");
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();
  expect(app.continued).toEqual([{ tab: 2, account: 0 }]);
});

test("a move within one organization says nothing about it", async () => {
  expect(await moveConfirm([0, 0])).not.toContain("Other organization");
});

test("confirming stops the chat, moves it and starts it again on the new account", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "Claude Code · work");

  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();

  expect(app.pty.killed).toEqual([1]);
  expect(app.continued).toEqual([{ tab: 2, account: 0 }]);
  expect(app.pty.spawned.map((s) => field(s, "account"))).toEqual([1, 0]);
});

test("a refused move keeps the tab on its account, still resumable, and says why", async () => {
  const app = core({ fails: "the other account already has this chat" });
  const root = await renderApp(() => SAVED, app.core);

  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();

  const popup = document.querySelector<HTMLElement>(".notice-popup");
  expect(popup?.textContent).toContain("Couldn't move to personal");
  expect(popup?.textContent).toContain(
    "Error: the other account already has this chat. The chat stays where it was.",
  );
  click(popup ?? root, "Close");
  await settle();
  expect(document.querySelector(".notice-popup")).toBeNull();
  expect(activeTitle(root)).toBe("Claude Code · work");
  expect(app.pty.spawned.map((s) => field(s, "account"))).toEqual([1]);
});

// The mocked core delivers channel messages through the callback the channel registered.
interface MockInternals {
  runCallback: (id: number, data: unknown) => void;
}

test("a limited tab offers the move on its row", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "Claude Code · work");
  const resetsAt = new Date(2026, 9, 30, 18, 40).getTime() / 1000;
  const channel = field(app.pty.spawned[0], "events") as { id: number };
  const internals = (
    window as unknown as { __TAURI_INTERNALS__: MockInternals }
  ).__TAURI_INTERNALS__;
  internals.runCallback(channel.id, {
    index: 0,
    message: { state: "limited", resetsAt },
  });
  await settle();

  const shortcut = root.querySelector<HTMLButtonElement>(".limit-continue");
  expect(shortcut?.textContent).toBe(
    `Out until ${resetText(resetsAt)} · move to personal`,
  );
  shortcut?.click();
  await settle();
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();

  expect(app.continued).toEqual([{ tab: 2, account: 0 }]);
});

test("while a move is under way the tab's menu offers no move, so it moves once", async () => {
  const app = core();
  let finish: () => void = () => undefined;
  const root = await renderApp(() => SAVED, {
    ...app.core,
    continue_on_account: (args: unknown) => {
      app.continued.push(args);
      return new Promise<void>((done) => (finish = done));
    },
  });

  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();
  await openMenu(root, "Claude Code · work");
  expect(menuItems(root)).toEqual(["Move to personal… (off)", "Accounts"]);
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();

  expect(app.continued).toHaveLength(1);
  finish();
  await settle();
  expect(app.pty.spawned.map((s) => field(s, "account"))).toEqual([0]);
});

test("a moving chat says where it is going on its row and in its pane until it restarts", async () => {
  const app = core();
  let finish: (() => void) | undefined;
  const root = await renderApp(() => SAVED, {
    ...app.core,
    continue_on_account: (args: unknown) => {
      app.continued.push(args);
      return new Promise<void>((resolve) => {
        finish = resolve;
      });
    },
  });
  await open(root, "Claude Code · work");
  const terminal = root.querySelector(".tab-view.shown .xterm");

  await openMenu(root, "Claude Code · work");
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();

  expect(root.querySelector(".moving-line")?.textContent).toBe(
    "Moving to personal…",
  );
  expect(
    root.querySelector(".tab-view.shown .terminal-notice")?.textContent,
  ).toBe("Moving to personal…");
  expect(app.pty.killed).toEqual([1]);
  // The stopped chat's exit shows no ended screen and starts no shell.
  emit(app.pty.spawned, 0, { exitCode: 0, ended: true });
  await settle();
  expect(root.querySelector(".tab-view.shown")?.textContent).not.toContain(
    "chat ended",
  );
  expect(app.pty.spawned).toHaveLength(1);

  finish?.();
  await settle();

  expect(root.querySelector(".moving-line")).toBeNull();
  expect(root.querySelector(".terminal-notice")).toBeNull();
  expect(app.pty.spawned).toHaveLength(2);
  expect(app.pty.spawned.map((s) => field(s, "account"))).toEqual([1, 0]);
  // One terminal throughout, so what it showed and its scroll stay until the resumed chat draws.
  expect(root.querySelector(".tab-view.shown .xterm")).toBe(terminal);
  expect(terminal).not.toBeNull();
});

// The Claude tab is the first row; a move renames it after its new account.
function showsShell(root: HTMLElement): boolean {
  return root.querySelector(".tab-row")?.querySelector(".icon-shell") != null;
}

test.each([
  ["a move resumes it on the new account", undefined, false],
  [
    "a refused move keeps it ended",
    "the other account already has this chat",
    true,
  ],
])("an ended chat: %s", async (_name, fails, stillEnded) => {
  const app = core({ fails });
  const root = await renderApp(() => SAVED, {
    ...app.core,
    tree_load: () => ({ tree: TREE, notice: null, ended: [2] }),
  });
  expect(showsShell(root)).toBe(true);

  await openMenu(root, "Claude Code · work");
  click(
    root.querySelector(".tab-menu") ?? root,
    "Move the ended chat to personal…",
  );
  await settle();
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();

  expect(showsShell(root)).toBe(stillEnded);
});

test("an ended tab offers only its own saved chat, and asks first since its shell may run a claude started by hand", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, {
    ...app.core,
    tree_load: () => ({ tree: TREE, notice: null, ended: [2] }),
  });

  await openMenu(root, "Claude Code · work");
  expect(menuItems(root)).toEqual([
    "Resume chat",
    "Move the ended chat to personal…",
    "Accounts",
  ]);
  click(
    root.querySelector(".tab-menu") ?? root,
    "Move the ended chat to personal…",
  );
  await settle();
  expect(root.querySelector(".menu-confirm")?.textContent).toContain(
    "Close the shell and move the chat to personal?",
  );
  // The picked item is gone, so the keyboard lands on Continue.
  expect(document.activeElement?.textContent).toBe("Move");
  click(root.querySelector(".menu-confirm") ?? root, "Cancel");
  await settle();

  expect(app.continued).toEqual([]);
});

async function openPill(root: HTMLElement): Promise<void> {
  await open(root, "Claude Code · work");
  root.querySelector<HTMLButtonElement>(".account-pill")?.click();
  await settle();
}

test("the account pill names the tab's account and offers the others, then Accounts", async () => {
  const root = await renderApp(() => SAVED, core().core);

  await openPill(root);

  expect(root.querySelector(".menu-account")?.textContent).toBe(
    "workuser@example.com · Pro",
  );
  expect(menuItems(root)).toEqual([
    "Move to personal…",
    "Start a task…",
    "Accounts",
  ]);
});

test("with one account the account pill offers Start a task and Accounts, which opens the page", async () => {
  const root = await renderApp(
    () => ({ ...SAVED, accounts: SAVED.accounts.slice(1) }),
    core().core,
  );

  await openPill(root);
  expect(menuItems(root)).toEqual(["Start a task…", "Accounts"]);
  click(root.querySelector(".tab-menu") ?? root, "Accounts");
  await settle();

  expect(root.querySelector(".tab-menu")).toBeNull();
  expect(root.querySelector("main h1")?.textContent).toBe("Accounts");
});

function removing(confirmedRemoves: unknown[], options: Options = {}) {
  let profiles = SAVED;
  const app = core(options);
  return {
    app,
    profiles: () => profiles,
    core: {
      ...app.core,
      remove_account: (args: unknown) => {
        confirmedRemoves.push(field(args, "confirmed"));
        if (field(args, "confirmed") !== true)
          return { kind: "inUse", tabs: ["alpha / Claude Code · work"] };
        profiles = {
          ...SAVED,
          accounts: SAVED.accounts.filter((a) => a.id !== 1),
          retired: SAVED.accounts.filter((a) => a.id === 1),
          revision: 1,
        };
        return { kind: "removed", profiles };
      },
    },
  };
}

function accountRow(root: HTMLElement, name: string): HTMLElement {
  const found = [...root.querySelectorAll<HTMLElement>(".accounts li")].find(
    (li) => li.querySelector("strong")?.textContent === name,
  );
  if (!found) throw new Error(`no ${name} account row`);
  return found;
}

test("removing an account with tabs asks where they go, moves them there, then removes it", async () => {
  const asked: unknown[] = [];
  const fake = removing(asked);
  const root = await renderApp(fake.profiles, fake.core);
  await open(root, "Claude Code · work");
  click(root, "Accounts");
  await settle();

  click(accountRow(root, "work"), "Remove");
  await settle();
  const confirm = () => root.querySelector<HTMLElement>(".row-confirm") ?? root;
  expect(confirm().textContent).toContain(
    "1 tab uses work: alpha / Claude Code · work.",
  );
  // The default is the account being removed, so the other one is offered.
  expect(confirm().querySelector("select")?.value).toBe("0");
  click(confirm(), "Move and remove work");
  await settle();
  await settle();

  expect(fake.app.continued).toEqual([{ tab: 2, account: 0 }]);
  expect(asked).toEqual([false, true]);
  expect(root.querySelectorAll(".tab-row.removed")).toHaveLength(0);
});

/** Removes "work" from the Accounts page, moving its tabs to personal. */
async function removeWork(fake: ReturnType<typeof removing>, extra = {}) {
  const root = await renderApp(fake.profiles, { ...fake.core, ...extra });
  await open(root, "Claude Code · work");
  click(root, "Accounts");
  await settle();
  click(accountRow(root, "work"), "Remove");
  await settle();
  click(root.querySelector(".row-confirm") ?? root, "Move and remove work");
  await settle();
  await settle();
  return root;
}

test("a chat that fails to move during a removal stays saved on its tab and says so", async () => {
  const fake = removing([], { fails: "the other account has it open" });
  const root = await removeWork(fake);

  expect(fake.app.continued).toEqual([{ tab: 2, account: 0 }]);
  // Not started afresh on personal: the tab keeps its chat for a later move.
  expect(
    fake.app.pty.spawned.filter((s) => field(s, "account") === 0),
  ).toHaveLength(0);
  expect(
    document.querySelector(".notice-popup, [role=alertdialog]")?.textContent,
  ).toContain("Claude Code · work couldn't move");
  await open(root, "Claude Code · work");
  expect(root.querySelector(".removed-note")?.textContent).toContain(
    "This chat is saved.",
  );
});

test("a Claude tab with no saved chat just starts on the account its old one's tabs go to", async () => {
  const fake = removing([], { fails: "this tab has no saved chat yet" });
  await removeWork(fake, { tab_has_chat: () => false });

  expect(field(fake.app.pty.spawned.at(-1), "account")).toBe(0);
});

/** "work" was removed in an earlier run: its tabs open on a removed account, the Claude tab's chat ended with it. */
function removedEarlier(options: Options = {}) {
  const app = core(options);
  return {
    app,
    profiles: () => ({
      ...SAVED,
      accounts: SAVED.accounts.filter((a) => a.id !== 1),
      retired: SAVED.accounts.filter((a) => a.id === 1),
    }),
    core: {
      ...app.core,
      tree_load: () => ({ tree: TREE, notice: null, ended: [2] }),
    },
  };
}

/** The removed account's Claude tab, shown with its row menu open. */
async function removedTabMenu(fake: ReturnType<typeof removedEarlier>) {
  const root = await renderApp(fake.profiles, fake.core);
  await open(root, "Claude Code · work");
  await openMenu(root, "Claude Code · work");
  expect(root.querySelector(".tab-menu")).not.toBeNull();
  return root;
}

test("a removed account's tab menu closes on Escape and on its backdrop, so the window takes clicks again", async () => {
  const root = await removedTabMenu(removedEarlier());

  press("Escape");
  await settle();
  expect(document.querySelector(".popover-backdrop")).toBeNull();

  await openMenu(root, "Claude Code · work");
  const backdrop = document.querySelector(".popover-backdrop");
  if (!backdrop) throw new Error("no backdrop");
  pressAndRelease(backdrop, backdrop);
  await settle();
  expect(document.querySelector(".popover-backdrop")).toBeNull();
});

test("a shortcut under an open menu opens no second layer, and Escape then clears the window", async () => {
  const root = await renderApp(() => SAVED, core().core);
  await openPill(root);

  press("F", { ctrlKey: true, shiftKey: true });
  press("?", { ctrlKey: true, shiftKey: true, code: "Slash" });
  await settle();
  expect(
    document.querySelectorAll(".popover-backdrop, .sheet-backdrop"),
  ).toHaveLength(1);

  press("Escape");
  await settle();
  expect(
    document.querySelectorAll(".popover-backdrop, .sheet-backdrop"),
  ).toHaveLength(0);
});

test("a shortcut under an open row menu opens no second layer either", async () => {
  const root = await renderApp(() => SAVED, core().core);
  await open(root, "Claude Code · work");
  await openMenu(root, "Claude Code · work");

  press("F", { ctrlKey: true, shiftKey: true });
  press("?", { ctrlKey: true, shiftKey: true, code: "Slash" });
  await settle();
  expect(
    document.querySelectorAll(".popover-backdrop, .sheet-backdrop"),
  ).toHaveLength(1);

  press("Escape");
  await settle();
  expect(
    document.querySelectorAll(".popover-backdrop, .sheet-backdrop"),
  ).toHaveLength(0);
});

test("a removed account's tab moves to the account picked in its menu", async () => {
  const fake = removedEarlier();
  const root = await removedTabMenu(fake);

  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();

  expect(document.querySelector(".popover-backdrop")).toBeNull();
  expect(fake.app.continued).toEqual([{ tab: 2, account: 0 }]);
});

test("a removed account's Claude tab moves its chat to the default account in one click", async () => {
  const fake = removedEarlier();
  const root = await renderApp(fake.profiles, fake.core);
  await open(root, "Claude Code · work");
  const note = () => root.querySelector<HTMLElement>(".removed-note") ?? root;
  expect(note().textContent).toContain("work was removed. This chat is saved.");

  click(note(), "Move to personal");
  await settle();

  expect(fake.app.continued).toEqual([{ tab: 2, account: 0 }]);
});

test("a first message sent just before its account's removal moves with its tab", async () => {
  const fake = removing([]);
  // The chat is saved only once the move has stopped the tab, so an early look finds none.
  await removeWork(fake, {
    tab_has_chat: () => fake.app.continued.length > 0,
  });

  expect(fake.app.continued).toEqual([{ tab: 2, account: 0 }]);
});

test.each(["its note", "its menu"])(
  "a Claude tab with no chat on a removed account starts fresh on the one picked in %s",
  async (from) => {
    const fake = removedEarlier({ fails: "this tab has no saved chat yet" });
    const fresh: unknown[] = [];
    // The tab may still be marked ended without a chat, which the core would open as a shell.
    const root = await renderApp(fake.profiles, {
      ...fake.core,
      tab_has_chat: () => false,
      tab_new_chat: (args: unknown) => {
        expect(fake.app.pty.spawned).toHaveLength(0);
        fresh.push(field(args, "tab"));
        return null;
      },
    });
    await open(root, "Claude Code · work");

    if (from === "its note") {
      click(root.querySelector(".removed-note") ?? root, "Move to personal");
    } else {
      await openMenu(root, "Claude Code · work");
      click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
    }
    await settle();
    await settle();

    expect(fresh).toEqual([2]);
    expect(fake.app.pty.spawned.map((s) => field(s, "account"))).toEqual([0]);
    expect(root.querySelector(".removed-note")).toBeNull();
    expect(document.querySelector(".notice-popup")).toBeNull();
  },
);

test("a tab on a removed account whose folder another account uses goes to it, with no note", async () => {
  const app = core();
  const [personal, work] = SAVED.accounts;
  if (!personal || !work) throw new Error("fixture changed");
  // The same folder spelled with a trailing separator.
  const back = { id: 5, name: "work again", configDir: `${work.configDir}/` };
  const root = await renderApp(
    () => ({ ...SAVED, accounts: [personal, back], retired: [work] }),
    app.core,
  );

  await open(root, "Claude Code · work again");

  expect(root.querySelector(".removed-note")).toBeNull();
  expect(field(app.pty.spawned.at(-1), "account")).toBe(5);
});

test("a tab starting reads its account's sign-in and login again, as a /login there may have changed them", async () => {
  const app = core();
  const statusOf: unknown[] = [];
  let loginReads = 0;
  const root = await renderApp(() => SAVED, {
    ...app.core,
    account_status: (args: unknown) => {
      statusOf.push(field(args, "id"));
      return { state: "loggedIn", summary: "user@example.com · Pro" };
    },
    account_logins: () => {
      loginReads += 1;
      return [];
    },
  });
  await settle();
  const [statusBefore, loginsBefore] = [statusOf.length, loginReads];

  await open(root, "Claude Code · work");
  await settle();

  expect(statusOf.slice(statusBefore)).toContain(1);
  expect(loginReads).toBeGreaterThan(loginsBefore);
});

test("an account signed in to the same login as another says so on its row", async () => {
  const root = await renderApp(() => SAVED, {
    ...core().core,
    account_logins: () => [
      { id: 0, sameAs: null, organization: 0 },
      { id: 1, sameAs: 0, organization: 0 },
    ],
  });
  click(root, "Accounts");
  await settle();

  expect(accountRow(root, "work").textContent).toContain(
    "Same login as personal",
  );
  expect(accountRow(root, "personal").textContent).not.toContain("Same login");
});

test("Cancel keeps an account its tabs use, and their programs run on", async () => {
  const asked: unknown[] = [];
  const fake = removing(asked);
  const root = await renderApp(fake.profiles, fake.core);
  await open(root, "Claude Code · work");
  click(root, "Accounts");
  await settle();

  click(accountRow(root, "work"), "Remove");
  await settle();
  click(root.querySelector(".row-confirm") ?? root, "Cancel");
  await settle();

  expect(asked).toEqual([false]);
  expect(root.querySelector(".row-confirm")).toBeNull();
  expect(fake.app.pty.killed).toEqual([]);
});

test("the core's refusal to remove the last account shows on its row", async () => {
  const root = await renderApp(
    () => ({ ...SAVED, accounts: SAVED.accounts.slice(1) }),
    {
      ...core().core,
      remove_account: () => {
        throw new Error("work is the only account, and Cerberus needs one.");
      },
    },
  );
  click(root, "Accounts");
  await settle();

  click(accountRow(root, "work"), "Remove");
  await settle();

  expect(
    accountRow(root, "work").querySelector(".row-error")?.textContent,
  ).toBe("Error: work is the only account, and Cerberus needs one.");
});

test("a colour picked on an account row is saved and every tag of that account follows it", async () => {
  const saved: unknown[] = [];
  let profiles = SAVED;
  const root = await renderApp(() => profiles, {
    ...core().core,
    set_account_color: (args: unknown) => {
      saved.push(args);
      profiles = {
        ...SAVED,
        accounts: SAVED.accounts.map((a) =>
          a.id === field(args, "id")
            ? { ...a, color: String(field(args, "color")) }
            : a,
        ),
        revision: 1,
      };
      return profiles;
    },
  });
  click(root, "Accounts");
  await settle();

  accountRow(root, "work")
    .querySelector<HTMLButtonElement>(".tag-button")
    ?.click();
  await settle();
  click(accountRow(root, "work"), "Teal");
  await settle();

  expect(saved).toEqual([{ id: 1, color: "teal" }]);
  expect(
    row(root, "Claude Code · work")
      .querySelector<HTMLElement>(".account-tag")
      ?.style.getPropertyValue("--account"),
  ).toBe("#4fb5a8");
});

test("a confirm from the account pill moves the tab it was opened for, even after switching tabs", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");
  await openPill(root);
  click(root.querySelector(".tab-menu") ?? root, "Move to personal…");
  await settle();
  expect(root.querySelector(".menu-confirm")).not.toBeNull();

  press("Tab", { ctrlKey: true, shiftKey: true });
  await settle();
  click(root.querySelector(".menu-confirm") ?? root, "Move");
  await settle();

  expect(app.continued).toEqual([{ tab: 2, account: 0 }]);
});

test("a shell left on a removed account moves to the default in one click, with no chat to move", async () => {
  const fake = removedEarlier();
  const root = await renderApp(fake.profiles, fake.core);

  await open(root, "shell");
  expect(root.querySelector(".removed-note")?.textContent).toContain(
    "work was removed.",
  );
  click(root.querySelector(".removed-note") ?? root, "Move to personal");
  await settle();

  expect(fake.app.pty.spawned.map((s) => field(s, "account"))).toEqual([0]);
  expect(fake.app.continued).toEqual([]);
  expect(root.querySelector(".removed-note")).toBeNull();
});

test("an ended chat on a removed account offers no Resume chat, only a move", async () => {
  const app = core();
  const root = await renderApp(
    () => ({
      ...SAVED,
      accounts: SAVED.accounts.filter((a) => a.id !== 1),
      retired: SAVED.accounts.filter((a) => a.id === 1),
    }),
    {
      ...app.core,
      tree_load: () => ({ tree: TREE, notice: null, ended: [2] }),
    },
  );

  await openMenu(root, "Claude Code · work");

  expect(menuItems(root)).toEqual(["Move to personal…", "Accounts"]);
});
