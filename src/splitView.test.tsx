import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import {
  activeTitle,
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

afterEach(cleanup);

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\p1` }],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: null,
      account: 0,
    },
    {
      id: 6,
      projectId: 1,
      parentId: null,
      title: "shell",
      program: "powershell",
      cwd: null,
      account: 1,
    },
  ],
  nextId: 7,
};

function core(extra: Record<string, (args: unknown) => unknown> = {}) {
  const pty = ptyCore();
  return {
    pty,
    core: {
      ...pty.core,
      tree_load: () => ({ tree: TREE, notice: null }),
      ...extra,
    },
  };
}

const views = (root: HTMLElement) =>
  [...root.querySelectorAll<HTMLElement>(".tab-view")].map((v) =>
    [...v.classList].filter((c) => c !== "tab-view").join(" "),
  );

/** Lays the chat area out at x 200..1000, y 40..640, as happy-dom has no layout. */
function layOut(root: HTMLElement): void {
  const stage = root.querySelector<HTMLElement>(".stage");
  if (!stage) throw new Error("no stage");
  stage.getBoundingClientRect = () => new DOMRect(200, 40, 800, 600);
}

/** Drags the tab's row by pointer from the sidebar to (x, y), checking the drop hint on the way. */
async function dragTo(
  root: HTMLElement,
  title: string,
  x: number,
  y: number,
  interrupt?: () => void,
): Promise<string | undefined> {
  const handle = row(root, title).querySelector<HTMLElement>(".tab-select");
  if (!handle) throw new Error("no handle");
  handle.setPointerCapture = () => undefined;
  handle.hasPointerCapture = () => false;
  const at = (type: string, clientX: number, clientY: number) => {
    const buttons = type === "pointerup" ? 0 : 1;
    handle.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        clientX,
        clientY,
        button: 0,
        buttons,
      }),
    );
  };
  at("pointerdown", 40, 100);
  at("pointermove", 120, 110);
  at("pointermove", x, y);
  await settle();
  const ghost = root.querySelector<HTMLElement>(".drag-ghost");
  // The dragged row follows the pointer, title and all.
  if (ghost?.textContent !== title) throw new Error(`no ghost of ${title}`);
  if (!ghost.style.transform.includes(`${String(x + 14)}px`)) {
    throw new Error("the ghost is not at the pointer");
  }
  const hint = root.querySelector(".split-drop")?.className;
  if (interrupt) {
    interrupt();
    await settle();
    if (root.querySelector(".drag-ghost")) throw new Error("the ghost stayed");
    return root.querySelector(".split-drop")?.className;
  }
  at("pointerup", x, y);
  handle.click();
  await settle();
  return hint;
}

test("a tab dragged onto the right half of the chat opens beside the shown tab", async () => {
  const app = core();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  layOut(root);

  expect(await dragTo(root, "shell", 800, 300)).toBe("split-drop over");
  // The ghost of the dragged row goes with the drop.
  expect(root.querySelector(".drag-ghost")).toBeNull();

  // The click that ends the drag doesn't select the dragged tab.
  expect(activeTitle(root)).toBe("planner");
  expect(views(root)).toEqual(["shown split-left", "shown split-right"]);
  expect(root.querySelector(".split-drop")).toBeNull();
  // The dragged tab's program started, so its half is not blank.
  expect(app.pty.spawned.map((s) => field(s, "tab"))).toEqual([3, 6]);
});

test.each([
  [
    "another window takes focus",
    () => window.dispatchEvent(new FocusEvent("blur")),
  ],
  [
    "Escape is pressed",
    () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })),
  ],
  [
    "the mouse comes back with no button held",
    () => window.dispatchEvent(new MouseEvent("mousemove", { buttons: 0 })),
  ],
])(
  "the split overlay clears and opens nothing when %s mid-drag",
  async (_name, interrupt) => {
    const app = core();
    const root = await renderApp(() => SAVED, app.core);
    await open(root, "planner");
    layOut(root);

    expect(await dragTo(root, "shell", 800, 300, interrupt)).toBeUndefined();

    expect(root.querySelector(".split-bar")).toBeNull();
    expect(views(root)).toEqual(["shown"]);
  },
);

test("in a split, typing outside the terminals goes to the side used last", async () => {
  const root = await renderApp(() => SAVED, core().core);
  await open(root, "planner");
  layOut(root);
  await dragTo(root, "shell", 800, 300);
  const inputs = [...root.querySelectorAll(".xterm-helper-textarea")];
  const typed = () => {
    if (document.activeElement instanceof HTMLElement)
      document.activeElement.blur();
    document.body.dispatchEvent(
      new KeyboardEvent("keydown", { key: "a", bubbles: true }),
    );
    return inputs.indexOf(document.activeElement ?? document.body);
  };

  expect(typed()).toBe(0);
  root
    .querySelectorAll(".tab-view")[1]
    ?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await settle();
  expect(typed()).toBe(1);
});

test("a tab dropped outside the chat opens no split", async () => {
  const root = await renderApp(() => SAVED, core().core);
  await open(root, "planner");
  layOut(root);

  expect(await dragTo(root, "shell", 100, 300)).toBe("split-drop");

  expect(root.querySelector(".split-bar")).toBeNull();
  expect(activeTitle(root)).toBe("planner");
});

test("a tab dropped on the left half goes on the left, and Swap sides exchanges the halves", async () => {
  const root = await renderApp(() => SAVED, core().core);
  await open(root, "planner");
  layOut(root);

  expect(await dragTo(root, "shell", 400, 300)).toBe("split-drop over left");
  const title = () =>
    root.querySelector(".split-bar .note-bar-text")?.textContent;
  expect(title()).toBe("alpha / shell and alpha / planner");
  // Views are in tab order: planner, then shell.
  expect(views(root)).toEqual(["shown split-right", "shown split-left"]);

  click(root.querySelector(".split-bar") ?? root, "Swap sides");
  await settle();

  expect(title()).toBe("alpha / planner and alpha / shell");
  expect(views(root)).toEqual(["shown split-left", "shown split-right"]);
  expect(activeTitle(root)).toBe("planner");
});

test("the shown tab dragged onto itself does nothing", async () => {
  const root = await renderApp(() => SAVED, core().core);
  await open(root, "planner");
  layOut(root);

  expect(await dragTo(root, "planner", 800, 300)).toBeUndefined();
  expect(root.querySelector(".split-bar")).toBeNull();
});

test("removing the project of one half ends the split, so no half comes back blank", async () => {
  const root = await renderApp(() => SAVED, {
    ...core().core,
    tree_load: () => ({
      tree: {
        projects: [
          ...TREE.projects,
          { id: 2, name: "beta", folder: String.raw`C:\code\p2` },
        ],
        tabs: [
          ...TREE.tabs,
          {
            id: 8,
            projectId: 2,
            parentId: null,
            title: "other",
            program: "claude",
            cwd: null,
            account: 1,
          },
        ],
        nextId: 9,
      },
      notice: null,
    }),
  });
  await open(root, "planner");
  layOut(root);
  await dragTo(root, "other", 800, 300);
  await open(root, "shell");

  click(root, "Remove beta");
  await settle();
  click(root, "Remove");
  await settle();
  await open(root, "planner");

  expect(root.querySelector(".split-bar")).toBeNull();
  expect(views(root).filter((v) => v.includes("split"))).toEqual([]);
});

test("the divider moves, resets to half on a double-click, and is saved", async () => {
  const shares: unknown[] = [];
  const app = core({
    set_split_share: (args: unknown) => {
      shares.push(field(args, "share"));
      return { ...SAVED, splitShare: field(args, "share") };
    },
  });
  const root = await renderApp(() => ({ ...SAVED, splitShare: 620 }), app.core);
  await open(root, "planner");
  layOut(root);
  await dragTo(root, "shell", 800, 300);
  const stage = root.querySelector<HTMLElement>(".stage");
  const edge = root.querySelector<HTMLElement>(".split-edge");
  expect(stage?.style.getPropertyValue("--split-share")).toBe("62%");

  edge?.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }),
  );
  await settle();
  expect(stage?.style.getPropertyValue("--split-share")).toBe("60%");

  if (!edge) throw new Error("no edge");
  edge.setPointerCapture = () => undefined;
  edge.hasPointerCapture = () => false;
  edge.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  edge.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: 520 }),
  );
  edge.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
  await settle();
  expect(stage?.style.getPropertyValue("--split-share")).toBe("40%");

  edge.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  await settle();

  expect(shares).toEqual([600, 400, 500]);
  expect(stage?.style.getPropertyValue("--split-share")).toBe("50%");
});

test("the divider shows only while a split does", async () => {
  const root = await renderApp(() => SAVED, core().core);
  await open(root, "planner");
  layOut(root);
  expect(root.querySelector(".split-edge")).toBeNull();

  await dragTo(root, "shell", 800, 300);
  expect(root.querySelector(".split-edge")).not.toBeNull();

  click(root, "Close split");
  await settle();
  expect(root.querySelector(".split-edge")).toBeNull();
});

/** Files dragged in from the OS, as the core reports them, over whatever `under` names. */
async function fileDrag(
  under: () => Element | null,
  type: "over" | "drop" | "leave",
  paths: string[] = [],
): Promise<void> {
  document.elementFromPoint = () => under();
  const position = { x: 500, y: 300 };
  if (type === "leave") await emitEvent("tauri://drag-leave", null);
  else if (type === "over") await emitEvent("tauri://drag-over", { position });
  else await emitEvent("tauri://drag-drop", { paths, position });
  await settle();
}

function pane(root: HTMLElement, tab: number): HTMLElement {
  const found = root.querySelector<HTMLElement>(
    `.tab-view[data-tab="${String(tab)}"]`,
  );
  if (!found) throw new Error(`no pane for tab ${String(tab)}`);
  return found;
}

function writesCore() {
  const writes: { id: number; data: string }[] = [];
  const app = core({
    pty_write: (args: unknown) => {
      writes.push({
        id: Number(field(args, "id")),
        data: String(field(args, "data")),
      });
    },
  });
  return { app, writes };
}

const DROPPED = [String.raw`C:\My Files\shot.png`, String.raw`C:\a\notes.txt`];

test("files dropped on a chat type their paths at the cursor, quoted for it, and never press Enter", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  const terminal = () => pane(root, 3).querySelector(".terminal");

  await fileDrag(terminal, "over");
  expect(pane(root, 3).classList.contains("file-over")).toBe(true);
  await fileDrag(terminal, "drop", DROPPED);

  expect(pane(root, 3).classList.contains("file-over")).toBe(false);
  expect(writes).toEqual([
    { id: 1, data: String.raw`"C:\My Files\shot.png" C:\a\notes.txt ` },
  ]);
  expect(writes.some((w) => /[\r\n]/.test(w.data))).toBe(false);
});

test("a file dropped on a chat that asks is not typed into its question", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  const terminal = () => pane(root, 3).querySelector(".terminal");
  emit(app.pty.spawned, 0, { state: "asking" });
  await settle();

  await fileDrag(terminal, "drop", DROPPED);

  expect(writes).toEqual([]);
  expect(root.textContent).toContain("Answer the chat's question first.");
  emit(app.pty.spawned, 0, { state: "working" });
  await settle();
  await fileDrag(terminal, "drop", DROPPED);
  expect(writes).toHaveLength(1);
});

test("a chat that asked for bracketed paste gets the paths as one paste, as a pasted image path", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  emit(app.pty.spawned, 0, new TextEncoder().encode("\x1b[?2004h").buffer);
  await settle();

  await fileDrag(() => pane(root, 3).querySelector(".terminal"), "drop", [
    String.raw`C:\My Files\shot.png`,
  ]);

  expect(writes.map((w) => w.data)).toEqual([
    String.raw`[200~"C:\My Files\shot.png" [201~`.replace(/\[20/g, "\x1b[20"),
  ]);
});

test("files dropped on the other half of a split type into it in its shell's quoting and give it the keyboard", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  layOut(root);
  await dragTo(root, "shell", 800, 300);
  expect(activeTitle(root)).toBe("planner");

  await fileDrag(() => pane(root, 6).querySelector(".terminal"), "over");
  expect(pane(root, 6).classList.contains("file-over")).toBe(true);
  expect(pane(root, 3).classList.contains("file-over")).toBe(false);
  await fileDrag(
    () => pane(root, 6).querySelector(".terminal"),
    "drop",
    DROPPED,
  );

  expect(activeTitle(root)).toBe("shell");
  expect(writes).toEqual([
    { id: 2, data: String.raw`'C:\My Files\shot.png' C:\a\notes.txt ` },
  ]);
  // The split stays, and tab drags still work beside file drops.
  expect(views(root)).toEqual(["shown split-left", "shown split-right"]);
});

test("files dropped anywhere but a terminal pane, or dragged away, type nothing", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");

  await fileDrag(() => root.querySelector(".tab-row"), "over");
  expect(root.querySelector(".file-over")).toBeNull();
  await fileDrag(() => root.querySelector(".tab-row"), "drop", DROPPED);
  await fileDrag(() => null, "drop", DROPPED);
  await fileDrag(() => pane(root, 3).querySelector(".terminal"), "over");
  await fileDrag(() => null, "leave");

  expect(root.querySelector(".file-over")).toBeNull();
  expect(writes).toEqual([]);
});

test("a claude started in a shell tab still gets the shell's quoting, since the shell may own the prompt again first", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "shell");
  const terminal = () => pane(root, 6).querySelector(".terminal");
  const shellRun = app.pty.spawned.length - 1;

  emit(app.pty.spawned, shellRun, {
    chat: "started",
    cwd: null,
    wrapped: false,
  });
  await settle();
  await fileDrag(terminal, "drop", [String.raw`C:\My Files\$(x).png`]);

  expect(writes.map((w) => w.data)).toEqual([
    String.raw`'C:\My Files\$(x).png' `,
  ]);
});

test("a file dropped on the shell of a chat that ended while it asked is typed there", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  emit(app.pty.spawned, 0, { state: "asking" });
  emit(app.pty.spawned, 0, { exitCode: 0, ended: true });
  await settle();
  await settle();

  await fileDrag(() => pane(root, 3).querySelector(".terminal"), "drop", [
    ...DROPPED,
  ]);

  expect(root.textContent).not.toContain("Answer the chat's question first.");
  expect(writes).toHaveLength(1);
});

test("a chat typed in a shell that ended while it asked holds back no drop either", async () => {
  const { app, writes } = writesCore();
  const root = await renderApp(() => SAVED, app.core);
  await open(root, "planner");
  emit(
    app.pty.spawned,
    0,
    { chat: "started", cwd: null, wrapped: true, cli: "claude" },
    { chat: "kept" },
    { state: "asking" },
    { chat: "ended", saved: true },
  );
  await settle();

  await fileDrag(() => pane(root, 3).querySelector(".terminal"), "drop", [
    ...DROPPED,
  ]);

  expect(writes).toHaveLength(1);
});
