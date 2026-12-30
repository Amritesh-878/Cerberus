import { render } from "solid-js/web";
import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import {
  cleanup,
  click,
  emit,
  field,
  open,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
} from "./harness";
import type { SavedTree } from "./saved";
import { type Sender, TerminalView } from "./Terminal";

afterEach(cleanup);

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const ALPHA = String.raw`C:\code\alpha`;
const PLANS = String.raw`C:\code\my "plans" ü`;
const COMMAND = `/add-dir ${PLANS}`;
const PASTED = `\x1b[200~${COMMAND}\x1b[201~`;
const PROFILES: Profiles = {
  ...SAVED,
  panel: { ...SAVED.panel, open: true },
};
const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: ALPHA }],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "gemini",
      program: "agy",
      cwd: ALPHA,
      account: null,
      dirs: [],
    },
  ],
  nextId: 4,
};

/** An app with one Antigravity tab, whose program draws its input as `agy` does and answers what is written. */
async function chat(
  answers: (data: string, draw: (text: string) => void) => void,
) {
  const pty = ptyCore();
  const writes: string[] = [];
  const saves: SavedTree[] = [];
  const show = (text: string) => {
    emit(pty.spawned, pty.spawned.length - 1, [
      ...new TextEncoder().encode(text),
    ]);
  };
  const rule = "─".repeat(20);
  /** The cursor is left right after the text. */
  const draw = (text: string) => {
    show(`\x1b[2J\x1b[H${rule}\r\n> ${text}\x1b7\r\n${rule}\r\nplan mode\x1b8`);
  };
  const root = await renderApp(() => PROFILES, {
    ...pty.core,
    "plugin:dialog|open": () => PLANS,
    tree_load: () => ({ tree: TREE, notice: null, ended: [] }),
    tree_save: (args: unknown) => {
      saves.push(field(args, "tree") as SavedTree);
    },
    tab_env: () => [],
    pty_write: (args: unknown) => {
      const data = String(field(args, "data"));
      writes.push(data);
      answers(data, draw);
    },
    panel_changes: () => ({ kind: "notRepo" }),
  });
  await open(root, "gemini");
  const says = async (state: string) => {
    emit(pty.spawned, pty.spawned.length - 1, { state });
    await settle();
  };
  const add = async () => {
    click(root, "Edit environment");
    await settle();
    const dialog = document.querySelector<HTMLElement>(".env-dialog");
    if (!dialog) throw new Error("no dialog");
    click(dialog, "Add folder…");
    await settle();
    const text = dialog.textContent;
    click(dialog, "Save");
    await settle();
    return text;
  };
  const alert = () => root.querySelector(".tab-alert")?.textContent ?? "";
  return { root, pty, writes, saves, draw, show, says, add, alert };
}

/** Takes the command as `agy` does: shown once pasted, gone after Enter. */
const takes = (data: string, draw: (text: string) => void) => {
  if (data === PASTED) draw(COMMAND);
  if (data === "\r") draw("");
};

test("a folder goes into an idle Antigravity chat as a paste, then Esc, then Enter", async () => {
  const agy = await chat(takes);
  agy.draw("");
  await agy.says("idle");

  expect(await agy.add()).toContain("Sent as /add-dir once the chat is idle.");

  await expect
    .poll(agy.alert, { timeout: 4_000 })
    .toContain(`Added ${PLANS} to the chat`);
  expect(agy.writes).toEqual([PASTED, "\x1b", "\r"]);
  expect(agy.saves.at(-1)?.tabs[0]?.dirs).toEqual([PLANS]);
});

test("nothing is typed while Gemini works, asks or is on another screen, and each is said", async () => {
  const agy = await chat(takes);
  agy.draw("");
  await agy.says("working");
  await agy.add();
  await expect.poll(agy.alert).toContain("Gemini is still working");

  await agy.says("asking");
  await expect
    .poll(agy.alert, { timeout: 3_000 })
    .toContain("Antigravity is asking you something");

  agy.show("\x1b[2J\x1b[H> Gemini 4 Neon\r\n  Gemini 4 Argon");
  await agy.says("idle");
  await expect
    .poll(agy.alert, { timeout: 3_000 })
    .toContain("input isn't on screen");
  expect(agy.writes).toEqual([]);

  agy.draw("");
  await expect.poll(agy.alert, { timeout: 4_000 }).toContain("Added");
  expect(agy.writes).toEqual([PASTED, "\x1b", "\r"]);
});

test("a draft in the input is left alone", async () => {
  const agy = await chat(takes);
  agy.draw("my draft");
  await agy.says("idle");
  await agy.add();

  await expect.poll(agy.alert).toContain("There's text in the chat's input");
  expect(agy.writes).toEqual([]);
});

test("a draft of spaces is left alone also with the cursor back at its start", async () => {
  // As `agy` draws them: spaces move the cursor and write nothing.
  const [atStart, atEnd] = ["", "\x1b[3C"];
  const agy = await chat((data, draw) => {
    if (data === "\x1b[H" || data === "\x7f") draw(atStart);
    else if (data === "\x1b[F") draw(atEnd);
    else takes(data, draw);
  });
  agy.draw(atEnd);
  await agy.says("idle");
  key(agy.root, "Home", 36);
  key(agy.root, "ArrowLeft", 37);
  await agy.add();
  await pause(3_200);
  expect(agy.alert()).toContain("There's text in the chat's input");
  expect(agy.writes).toEqual(["\x1b[H", "\x1b[D"]);

  key(agy.root, "End", 35);
  await settle();
  key(agy.root, "Backspace", 8);
  await expect.poll(agy.alert, { timeout: 6_000 }).toContain("Added");
  expect(agy.writes.slice(-3)).toEqual([PASTED, "\x1b", "\r"]);
}, 15_000);

test("Enter is never pressed when a question took the screen or the user typed meanwhile", async () => {
  const asked = await chat((data) => {
    if (data === PASTED) void asked.says("asking");
  });
  asked.draw("");
  await asked.says("idle");
  await asked.add();
  await expect
    .poll(asked.alert, { timeout: 4_000 })
    .toContain("Antigravity is asking you something");
  expect(asked.writes).toEqual([PASTED]);
  await cleanup();

  const typed = await chat((data, draw) => {
    if (data !== PASTED) return;
    draw(`${COMMAND}h`);
    arrow(typed.root);
  });
  typed.draw("");
  await typed.says("idle");
  await typed.add();
  await expect
    .poll(typed.alert, { timeout: 6_000 })
    .toContain("There's text in the chat's input");
  expect(typed.writes).not.toContain("\r");
}, 15_000);

test("a chat that doesn't show the command gets it once, and no Enter", async () => {
  const agy = await chat(() => undefined);
  agy.draw("");
  await agy.says("idle");
  await agy.add();

  await expect
    .poll(agy.alert, { timeout: 5_000 })
    .toContain("Antigravity hasn't shown /add-dir");
  expect(agy.writes).toEqual([PASTED]);
}, 10_000);

test("what Cerberus types counts as text in the input until its Enter", async () => {
  const pty = ptyCore();
  await renderApp(() => PROFILES, { ...pty.core, pty_write: () => null });
  let sender: Sender | undefined;
  const dispose = render(
    () => (
      <TerminalView
        tab={9}
        spec={{ program: "agy", args: [], cwd: ALPHA, account: null }}
        run={1}
        kind="cli"
        imagePasteKey={null}
        input={null}
        active
        onRestart={() => undefined}
        onState={() => undefined}
        onExit={() => undefined}
        onEnded={() => undefined}
        onSender={(given) => {
          sender = given;
          return () => undefined;
        }}
      />
    ),
    document.body.appendChild(document.createElement("div")),
  );
  await settle();

  expect(sender?.empty()).toBe(true);
  sender?.keys(PASTED);
  expect(sender?.empty()).toBe(false);
  expect(sender?.quiet()).toBe(Infinity);
  sender?.keys("\x1b");
  expect(sender?.empty()).toBe(false);
  sender?.keys("\r");
  expect(sender?.empty()).toBe(true);
  expect(sender?.entered()).toBe(-Infinity);
  dispose();
});

/** A key that types nothing the chat would show. */
function arrow(root: HTMLElement): void {
  key(root, "ArrowLeft", 37);
}
function key(root: HTMLElement, name: string, keyCode: number): void {
  root.querySelector(".xterm-helper-textarea")?.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: name,
      keyCode,
      bubbles: true,
      cancelable: true,
    }),
  );
}

test("a key the user just pressed holds the command back, though the input is empty", async () => {
  const agy = await chat(takes);
  agy.draw("");
  await agy.says("idle");
  arrow(agy.root);
  await agy.add();
  await pause(1_200);
  expect(agy.writes).toEqual(["\x1b[D"]);

  await expect.poll(agy.alert, { timeout: 5_000 }).toContain("Added");
  expect(agy.writes).toEqual(["\x1b[D", PASTED, "\x1b", "\r"]);
}, 10_000);

test("a chat that exits while the folder waits loses the note, and its next start has the folder", async () => {
  const agy = await chat(takes);
  agy.draw("");
  await agy.says("working");
  await agy.add();
  expect(agy.alert()).toContain("still working");

  emit(agy.pty.spawned, 0, { exitCode: 0 });
  await expect.poll(agy.alert, { timeout: 3_000 }).toBe("");
  click(agy.root.querySelector(".exit-bar") ?? agy.root, "Start again");
  await settle();
  expect(field(field(agy.pty.spawned[1], "request"), "dirs")).toEqual([PLANS]);
  agy.draw("");
  await agy.says("idle");
  await pause(3_000);
  expect(agy.writes).toEqual([]);
}, 12_000);

test("a tab closed while its folder waits types nothing", async () => {
  const agy = await chat(takes);
  agy.draw("");
  await agy.says("working");
  await agy.add();
  click(row(agy.root, "gemini"), "Close gemini");
  await settle();
  await pause(1_500);

  expect(agy.saves.at(-1)?.tabs).toEqual([]);
  expect(agy.writes).toEqual([]);
}, 10_000);

test("a folder removed again while it waited is not typed", async () => {
  const agy = await chat(takes);
  agy.draw("");
  await agy.says("working");
  await agy.add();
  click(agy.root, "Edit environment");
  await settle();
  const dialog = document.querySelector<HTMLElement>(".env-dialog");
  if (!dialog) throw new Error("no dialog");
  dialog
    .querySelector<HTMLElement>('.env-row [aria-label^="Remove my"]')
    ?.click();
  click(dialog, "Save");
  await settle();
  expect(agy.saves.at(-1)?.tabs[0]?.dirs).toEqual([]);

  await agy.says("idle");
  await pause(1_500);
  expect(agy.writes).toEqual([]);
});
