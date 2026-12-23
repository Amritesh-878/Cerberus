import { afterEach, expect, test } from "vitest";

import {
  CHOICES,
  cleanup,
  click,
  emit,
  field,
  open,
  press,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
} from "./harness";
import { bigChatNote, resumeFailedText } from "./chatFile";
import type { ProgramChoice } from "./pty";
import type { SavedTree } from "./saved";

afterEach(cleanup);

const AGY: ProgramChoice = {
  id: "agy",
  label: "Antigravity CLI",
  program: String.raw`C:\npm\agy.cmd`,
  args: [],
  imagePasteKey: null,
  isShell: false,
  installCommand: null,
  installShell: null,
  searched: null,
};

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\p1` }],
  tabs: [
    {
      id: 2,
      projectId: 1,
      parentId: null,
      title: "agent",
      program: "agy",
      cwd: String.raw`C:\code\p1`,
      account: null,
    },
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "shell",
      program: "powershell",
      cwd: String.raw`C:\code\p1`,
      account: 1,
    },
    {
      id: 4,
      projectId: 1,
      parentId: null,
      title: "chat",
      program: "claude",
      cwd: String.raw`C:\code\p1`,
      account: 1,
    },
  ],
  nextId: 5,
};

async function app() {
  const pty = ptyCore();
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
    tab_has_chat: () => false,
  });
  return { root, spawned: pty.spawned, killed: pty.killed };
}

// What a start asked the core for, without the pane's size.
function started(args: unknown) {
  const request = field(args, "request");
  return {
    program: field(request, "program"),
    args: field(request, "args"),
    cwd: field(request, "cwd"),
    account: field(args, "account"),
  };
}

function paneText(root: HTMLElement): string {
  return root.querySelector(".tab-view.shown .xterm-rows")?.textContent ?? "";
}

async function openMenu(root: HTMLElement, title: string): Promise<string[]> {
  row(root, title).dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, clientX: 20, clientY: 40 }),
  );
  await settle();
  return [...root.querySelectorAll(".tab-menu [role=menuitem]")].map((b) =>
    b.textContent.trim(),
  );
}

function exitBar(root: HTMLElement): HTMLElement | null {
  return root.querySelector(".exit-bar");
}

test("an exited Antigravity CLI says how to start again, and Start again runs it as before", async () => {
  const { root, spawned } = await app();
  await open(root, "agent");
  expect(exitBar(root)).toBeNull();

  emit(spawned, 0, { exitCode: 0 });
  await settle();

  expect(paneText(root)).toContain(
    "Antigravity CLI exited (code 0). Press Enter to start it again.",
  );
  expect(exitBar(root)?.textContent).toContain("Antigravity CLI exited.");
  click(exitBar(root) as HTMLElement, "Start again");
  await settle();

  expect(spawned).toHaveLength(2);
  expect(started(spawned[1])).toEqual(started(spawned[0]));
  expect(exitBar(root)).toBeNull();
});

test("Continue last chat starts Antigravity CLI with --continue, once", async () => {
  const { root, spawned } = await app();
  await open(root, "agent");
  emit(spawned, 0, { exitCode: 0 });
  await settle();

  click(exitBar(root) as HTMLElement, "Continue last chat");
  await settle();
  expect(started(spawned[1]).args).toEqual(["--continue"]);

  emit(spawned, 1, { exitCode: 0 });
  await settle();
  click(exitBar(root) as HTMLElement, "Start again");
  await settle();
  expect(started(spawned[2]).args).toEqual([]);
});

test("Enter in an exited pane starts its program again; other keys do nothing", async () => {
  const { root, spawned } = await app();
  await open(root, "agent");
  emit(spawned, 0, { exitCode: 0 });
  await settle();
  const input = root.querySelector<HTMLTextAreaElement>(
    ".tab-view.shown .xterm-helper-textarea",
  );
  if (!input) throw new Error("no terminal input");

  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "a", keyCode: 65, bubbles: true }),
  );
  await settle();
  expect(spawned).toHaveLength(1);
  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", keyCode: 13, bubbles: true }),
  );
  await settle();

  expect(spawned).toHaveLength(2);
  expect(started(spawned[1])).toEqual(started(spawned[0]));
});

test("an exited shell offers Start again in its menu and bar, with no chat to continue", async () => {
  const { root, spawned } = await app();
  await open(root, "shell");
  // A running shell has nothing in its menu, so the menu does not open.
  expect(await openMenu(root, "shell")).toEqual([]);

  emit(spawned, 0, { exitCode: 1 });
  await settle();

  expect(paneText(root)).toContain("PowerShell exited (code 1).");
  expect(exitBar(root)?.textContent).toBe("PowerShell exited.Start again");
  expect(await openMenu(root, "shell")).toContain("Start again");
  click(root.querySelector(".tab-menu") as HTMLElement, "Start again");
  await settle();

  expect(spawned).toHaveLength(2);
  expect(started(spawned[1])).toEqual({
    program: String.raw`C:\ps\powershell.exe`,
    args: ["-NoLogo"],
    cwd: String.raw`C:\code\p1`,
    account: 1,
  });
});

test("a Claude tab whose claude exits without ending its chat offers Start again, which runs it as before", async () => {
  const { root, spawned } = await app();
  await open(root, "chat");

  emit(spawned, 0, { exitCode: 2, ended: false });
  await settle();

  expect(paneText(root)).toContain(
    "Claude Code exited (code 2). Press Enter to start it again.",
  );
  expect(exitBar(root)?.textContent).toBe("Claude Code exited.Start again");
  expect(await openMenu(root, "chat")).toContain("Start again");
  click(root.querySelector(".tab-menu") as HTMLElement, "Start again");
  await settle();

  expect(spawned).toHaveLength(2);
  expect(started(spawned[1])).toEqual(started(spawned[0]));
});

test('an exit with no code says so, never "undefined"', async () => {
  const { root, spawned } = await app();
  await open(root, "chat");

  emit(spawned, 0, { exitCode: null, ended: false });
  await settle();

  expect(paneText(root)).toContain(
    "Claude Code exited (no exit code). Press Enter to start it again.",
  );
  expect(paneText(root)).not.toContain("undefined");
});

// Every start resumes the tab's chat, as the core plans it for a tab with a saved one.
async function resumingApp(size: number | null) {
  const pty = ptyCore();
  const calls: string[] = [];
  // The chat the core reports for the tab; a test changes it as a new chat would.
  const chat = { id: "11111111-1111-4111-8111-111111111111" };
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    pty_spawn: (args: unknown) => ({
      ...(pty.core.pty_spawn(args) as object),
      resume: "resuming",
    }),
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
    tab_chat_size: () =>
      size === null ? null : { chat: chat.id, bytes: size },
    tab_new_chat: (args: unknown) => {
      calls.push(`new chat ${String(field(args, "tab"))}`);
      return null;
    },
  });
  return { root, spawned: pty.spawned, calls, chat };
}

const MB = 1024 * 1024;

test("a resume that dies at start twice stops offering Enter, says why, and offers a new chat or another try", async () => {
  const { root, spawned, calls } = await resumingApp(157 * MB);
  await open(root, "chat");

  emit(spawned, 0, { exitCode: null, ended: false });
  await settle();
  expect(paneText(root)).toContain("Press Enter to start it again.");
  click(exitBar(root) as HTMLElement, "Start again");
  await settle();
  expect(spawned).toHaveLength(2);

  emit(spawned, 1, { exitCode: null, ended: false });
  await settle();
  await settle();

  expect(paneText(root)).toContain(
    "Claude Code exited (no exit code). Claude Code couldn't resume this chat.",
  );
  expect(exitBar(root)?.textContent).toContain(
    "Claude Code couldn't resume this chat. Its file is 157 MB, which may be too big to load.",
  );
  // Enter in the pane no longer starts it again.
  const area = root.querySelector<HTMLTextAreaElement>(
    ".tab-view.shown .xterm-helper-textarea",
  );
  area?.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", keyCode: 13, bubbles: true }),
  );
  await settle();
  expect(spawned).toHaveLength(2);

  click(exitBar(root) as HTMLElement, "New chat in this tab");
  await settle();
  await settle();
  expect(calls).toEqual(["new chat 4"]);
  expect(spawned).toHaveLength(3);
  expect(exitBar(root)).toBeNull();
});

test("a resume whose exit arrives before the start's own answer still counts toward the guard", async () => {
  const pty = ptyCore();
  const held: (() => void)[] = [];
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    // The answer waits until the test lets it go, so the exit can come first.
    pty_spawn: (args: unknown) =>
      new Promise((answer) => {
        const reply = {
          ...(pty.core.pty_spawn(args) as object),
          resume: "resuming",
        };
        held.push(() => {
          answer(reply);
        });
      }),
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
  });
  await open(root, "chat");
  for (const nth of [0, 1]) {
    emit(pty.spawned, nth, { exitCode: 1, ended: false });
    await settle();
    held[nth]?.();
    await settle();
    if (nth === 0) click(exitBar(root) as HTMLElement, "Start again");
    await settle();
  }

  expect(exitBar(root)?.textContent).toContain(
    "Claude Code couldn't resume this chat.",
  );
});

test("Try again starts the chat once more, and a failure says so again instead of looping", async () => {
  const { root, spawned } = await resumingApp(3 * MB);
  await open(root, "chat");
  for (const nth of [0, 1]) {
    emit(spawned, nth, { exitCode: 1, ended: false });
    await settle();
    if (nth === 0) click(exitBar(root) as HTMLElement, "Start again");
    await settle();
  }
  // A small file is not named as the cause.
  expect(exitBar(root)?.textContent).toBe(
    "Claude Code couldn't resume this chat.New chat in this tabTry again",
  );

  click(exitBar(root) as HTMLElement, "Try again");
  await settle();
  emit(spawned, 2, { exitCode: 1, ended: false });
  await settle();

  expect(spawned).toHaveLength(3);
  expect(exitBar(root)?.textContent).toContain(
    "Claude Code couldn't resume this chat.",
  );
});

test("a resumed chat that came up before it exited offers Enter as before", async () => {
  const { root, spawned } = await resumingApp(null);
  await open(root, "chat");
  for (const nth of [0, 1]) {
    emit(spawned, nth, { state: "idle" }, { exitCode: 0, ended: false });
    await settle();
    if (nth === 0) click(exitBar(root) as HTMLElement, "Start again");
    await settle();
  }

  expect(exitBar(root)?.textContent).toContain("Start again");
  expect(paneText(root)).toContain("Press Enter to start it again.");
});

test("output that Tauri sends as a plain array is drawn, and the tab keeps running", async () => {
  const { root, spawned, killed } = await app();
  await open(root, "chat");

  // After one failed fetch over its custom protocol, Tauri sends output of 1 KiB or more like this.
  emit(spawned, 0, [...new TextEncoder().encode("still-here")]);
  await settle();

  expect(paneText(root)).toContain("still-here");
  expect(paneText(root)).not.toContain("exited");
  expect(exitBar(root)).toBeNull();
  expect(killed).toEqual([]);
});

test("a lost connection says so, and Restart ends the old program before the new one starts", async () => {
  const { root, spawned, killed } = await app();
  await open(root, "chat");

  emit(spawned, 0, { lost: true });
  await settle();

  expect(paneText(root)).toContain(
    "Lost connection to Claude Code. Press Enter to restart it.",
  );
  expect(exitBar(root)?.textContent).toBe(
    "Lost connection to Claude Code.Restart",
  );
  click(exitBar(root) as HTMLElement, "Restart");
  await settle();

  expect(killed).toEqual([1]);
  expect(spawned).toHaveLength(2);
  expect(started(spawned[1])).toEqual(started(spawned[0]));
  expect(exitBar(root)).toBeNull();
});

test("a lost connection keeps its bar though the chat's watcher still reports", async () => {
  const { root, spawned } = await app();
  await open(root, "chat");

  emit(spawned, 0, { lost: true }, { state: "working" }, { state: "idle" });
  await settle();

  expect(exitBar(root)?.textContent).toBe(
    "Lost connection to Claude Code.Restart",
  );
});

test("after a lost connection, the shell an ended chat leaves takes the keys", async () => {
  const { root, spawned } = await app();
  await open(root, "chat");
  emit(spawned, 0, { lost: true }, { exitCode: 0, ended: true });
  await settle();
  await settle();
  expect(spawned).toHaveLength(2);
  const input = root.querySelector<HTMLTextAreaElement>(
    ".tab-view.shown .xterm-helper-textarea",
  );
  if (!input) throw new Error("no terminal input");

  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", keyCode: 13, bubbles: true }),
  );
  await settle();

  // Enter went to the shell; it did not ask for another start.
  expect(spawned).toHaveLength(2);
});

test("Start again after an exit kills nothing, since the core already ended the program", async () => {
  const { root, spawned, killed } = await app();
  await open(root, "chat");
  emit(spawned, 0, { exitCode: 2, ended: false });
  await settle();

  click(exitBar(root) as HTMLElement, "Start again");
  await settle();

  expect(spawned).toHaveLength(2);
  expect(killed).toEqual([]);
});

function pressEnter(root: HTMLElement): void {
  root
    .querySelector<HTMLTextAreaElement>(
      ".tab-view.shown .xterm-helper-textarea",
    )
    ?.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Enter",
        keyCode: 13,
        bubbles: true,
      }),
    );
}

test("a tab whose start fails offers Enter and Start again, and either tries once more", async () => {
  const pty = ptyCore();
  let failures = 2;
  let tries = 0;
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    pty_spawn: (args: unknown) => {
      tries += 1;
      if (failures > 0) {
        failures -= 1;
        throw new Error("this tab's last program is still running");
      }
      return pty.core.pty_spawn(args);
    },
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
  });
  await open(root, "chat");
  await settle();

  expect(paneText(root)).toContain("this tab's last program is still running");
  expect(paneText(root)).toContain("Press Enter to start it again.");
  expect(exitBar(root)?.textContent).toBe(
    "Claude Code didn't start.Start again",
  );
  expect(await openMenu(root, "chat")).toContain("Start again");
  press("Escape");
  await settle();

  pressEnter(root);
  await settle();
  await settle();
  expect(tries).toBe(2);
  click(exitBar(root) as HTMLElement, "Start again");
  await settle();
  await settle();

  expect(tries).toBe(3);
  expect(exitBar(root)).toBeNull();
});

test("starting or moving one tab again leaves the others' programs running", async () => {
  const { root, spawned, killed } = await app();
  await open(root, "shell");
  await open(root, "agent");
  await open(root, "chat");
  emit(spawned, 1, { exitCode: 0 });
  await settle();

  await open(root, "agent");
  click(exitBar(root) as HTMLElement, "Start again");
  await settle();
  expect(spawned).toHaveLength(4);
  expect(killed).toEqual([]);

  await openMenu(root, "chat");
  click(root.querySelector(".tab-menu") as HTMLElement, "Move to personal…");
  await settle();
  click(root.querySelector(".menu-confirm") as HTMLElement, "Move");
  await settle();
  await settle();

  // Only the moved chat's own program ended, and only it started again.
  expect(killed).toEqual([3]);
  expect(spawned).toHaveLength(5);
  expect(field(spawned[4], "account")).toBe(0);
});

/** The "chat" tab after its chat ended, running the shell the core opened in its place. */
async function endedShell() {
  const running = await app();
  await open(running.root, "chat");
  emit(running.spawned, 0, { exitCode: 0, ended: true });
  await settle();
  await settle();
  expect(running.spawned).toHaveLength(2);
  return running;
}

test.each([
  ["exits", { exitCode: 0, ended: false }, "Shell exited.Start again"],
  ["is lost", { lost: true }, "Lost connection to Shell.Restart"],
])(
  "an ended chat's shell that %s can be started again, and the chat still resumed",
  async (_, event, bar) => {
    const { root, spawned } = await endedShell();

    emit(spawned, 1, event);
    await settle();

    expect(exitBar(root)?.textContent).toBe(bar);
    const menu = await openMenu(root, "chat");
    expect(menu).toContain("Start again");
    expect(menu).toContain("Resume chat");
    press("Escape");
    await settle();
    pressEnter(root);
    await settle();

    expect(spawned).toHaveLength(3);
    expect(exitBar(root)).toBeNull();
    expect(await openMenu(root, "chat")).toContain("Resume chat");
  },
);

test("the shell an ended chat left behind exits with its own line, not as Claude Code", async () => {
  const { root, spawned } = await app();
  await open(root, "chat");
  emit(spawned, 0, { exitCode: 0, ended: true });
  await settle();
  await settle();

  emit(spawned, 1, { exitCode: 0, ended: false });
  await settle();

  expect(paneText(root)).toContain(
    "Shell exited (code 0). Press Enter to start it again.",
  );
  expect(paneText(root)).not.toContain("Claude Code exited");
});

test("an ended chat offers Resume chat, not Start again", async () => {
  const { root, spawned } = await app();
  await open(root, "chat");

  emit(spawned, 0, { exitCode: 0, ended: true });
  await settle();

  expect(exitBar(root)).toBeNull();
  const menu = await openMenu(root, "chat");
  expect(menu).toContain("Resume chat");
  expect(menu).not.toContain("Start again");
});

function checkedCore(checked: unknown[]) {
  const pty = ptyCore();
  return {
    ...pty.core,
    list_programs: () => [...CHOICES, AGY],
    tree_load: () => ({ tree: TREE, notice: null }),
    tree_save: () => null,
    account_status: (args: unknown) => {
      checked.push(field(args, "id"));
      return { state: "loggedIn", summary: "signed in" };
    },
  };
}

test("closing a tab checks only its own account's sign-in again", async () => {
  const checked: unknown[] = [];
  const root = await renderApp(() => SAVED, checkedCore(checked));
  // The neighbour starts first, so its own start check is over before the close.
  await open(root, "chat");
  await open(root, "shell");
  await settle();
  checked.length = 0;

  press("W", { ctrlKey: true, shiftKey: true });
  await settle();

  expect(root.querySelectorAll(".tab-row")).toHaveLength(2);
  expect(checked).toEqual([1]);
});

test("closing a tab with no account checks every account, since it ran in the default folder", async () => {
  const checked: unknown[] = [];
  const root = await renderApp(() => SAVED, checkedCore(checked));
  await open(root, "shell");
  await open(root, "agent");
  await settle();
  checked.length = 0;

  press("W", { ctrlKey: true, shiftKey: true });
  await settle();

  expect(root.querySelectorAll(".tab-row")).toHaveLength(2);
  expect(new Set(checked)).toEqual(new Set([0, 1]));
});

test("a chat past 100 MB gets a note once at the end of a turn, and a new chat in the tab its own", async () => {
  const { root, spawned, chat } = await resumingApp(120 * MB);
  await open(root, "chat");
  const alert = () => root.querySelector(".tab-alert span")?.textContent;
  const NOTE =
    "This chat is 120 MB. Compact it or start a new one soon; very large chats can fail to resume.";

  emit(spawned, 0, { state: "idle" });
  await settle();
  await settle();
  expect(alert()).toBe(NOTE);
  click(root.querySelector(".tab-alert") as HTMLElement, "Dismiss");
  await settle();

  emit(spawned, 0, { state: "working" }, { state: "idle" });
  await settle();
  await settle();
  expect(alert(), "the same chat is told once").toBeUndefined();

  chat.id = "22222222-2222-4222-8222-222222222222";
  emit(spawned, 0, { state: "working" }, { state: "idle" });
  await settle();
  await settle();
  expect(alert()).toBe(NOTE);
});

test("the size words: none below 100 MB, rounded megabytes above", () => {
  expect(bigChatNote(null)).toBeUndefined();
  expect(bigChatNote(99 * MB)).toBeUndefined();
  expect(resumeFailedText(99 * MB)).toBe(
    "Claude Code couldn't resume this chat.",
  );
  expect(resumeFailedText(100 * MB)).toBe(
    "Claude Code couldn't resume this chat. Its file is 100 MB, which may be too big to load.",
  );
});

test.each(["agent", "shell"])(
  "large output sent as a number array shows as output in the %s tab, with no exit",
  async (title) => {
    const { root, spawned, killed } = await app();
    await open(root, title);
    // After one failed custom-protocol fetch, Tauri sends 1 KiB or more this way.
    const bytes = new TextEncoder().encode(
      `${"working\r\n".repeat(200)}still here`,
    );
    expect(bytes.length).toBeGreaterThan(1024);

    emit(spawned, 0, [...bytes], [...bytes]);
    await settle();

    expect(paneText(root)).toContain("still here");
    expect(paneText(root)).not.toContain("exited");
    expect(exitBar(root)).toBeNull();
    expect(spawned).toHaveLength(1);
    expect(killed).toEqual([]);
  },
);
