import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import type { CheckChange, CheckItem } from "./checklist";
import {
  button,
  cleanup,
  click,
  field,
  open,
  press,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import type { SavedTab, SavedTree } from "./saved";

afterEach(cleanup);

const FOLDER = String.raw`C:\code\alpha`;

function tab(id: number, title: string, program: string): SavedTab {
  return {
    id,
    projectId: 1,
    parentId: null,
    title,
    program,
    cwd: FOLDER,
    account: 1,
  };
}

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: FOLDER }],
  tabs: [
    tab(3, "planner", "claude"),
    tab(4, "coder", "claude"),
    tab(5, "gravity", "agy"),
    tab(6, "codex", "codex"),
    tab(7, "shell", "powershell"),
  ],
  nextId: 8,
};

const PROFILES: Profiles = {
  ...SAVED,
  panel: { ...SAVED.panel, open: true },
};

const item = (id: number, text: string, done = false): CheckItem => ({
  id,
  text,
  done,
});

/** A core that keeps tab 3's list as the real one does, and lets a test change it as Claude would. */
function checklistCore(
  first: CheckItem[],
  view: { notice?: string; off?: string } = {},
) {
  let items = structuredClone(first);
  let list = 1;
  const changes: { tab: unknown; change: CheckChange }[] = [];
  const refused: CheckChange[] = [];
  let refuse: string | undefined;
  let held: Promise<void> | undefined;
  const tell = async (next: CheckItem[], id = 3) => {
    if (id === 3) items = next;
    // The page keeps what it is sent, so each event is its own copy, as from the real core.
    await emitEvent("checklist", {
      tab: id,
      list: id === 3 ? list : 1,
      items: structuredClone(next),
    });
  };
  const byClaude = async (next: CheckItem[], id = 3) => {
    await tell(next, id);
    await settle();
  };
  return {
    changes,
    refused,
    byClaude,
    /** The tab moves on to another chat, as after `/clear` or `/resume`; `heard: false` is before the page knows. */
    otherChat: async (next: CheckItem[], heard = true) => {
      list += 1;
      items = next;
      if (heard) await byClaude(next);
    },
    refuse: (why: string | undefined) => {
      refuse = why;
    },
    /** Holds every change until the promise settles, as a slow disk would. */
    hold: (until: Promise<void>) => {
      held = until;
    },
    core: {
      ...ptyCore().core,
      tree_load: () => ({ tree: TREE, notice: null }),
      panel_changes: () => ({ kind: "notRepo" }),
      panel_skills: () => [],
      panel_connectors: () => ({ servers: [], unreadable: [] }),
      checklists_view: () => ({
        lists: { 3: { list: 1, items: structuredClone(first) } },
        notice: view.notice ?? null,
        off: view.off ?? null,
      }),
      checklist_change: async (args: unknown) => {
        const change = field(args, "change") as CheckChange;
        if (field(args, "list") !== list) {
          refused.push(change);
          throw new Error("This tab moved on to another chat.");
        }
        changes.push({ tab: field(args, "tab"), change });
        await held;
        if (refuse !== undefined) throw new Error(refuse);
        await tell(applied(items, change));
      },
    },
  };
}

function applied(items: CheckItem[], change: CheckChange): CheckItem[] {
  switch (change.kind) {
    case "add":
      return [
        ...items,
        item(Math.max(0, ...items.map((i) => i.id)) + 1, change.text),
      ];
    case "tick":
      return items.map((i) =>
        i.id === change.id ? { ...i, done: change.done } : i,
      );
    case "edit":
      return items.map((i) =>
        i.id === change.id ? { ...i, text: change.text } : i,
      );
    case "remove":
      return items.filter((i) => i.id !== change.id);
    case "clear":
      return items.filter((i) => !change.ids.includes(i.id));
    case "move": {
      const moved = items.find((i) => i.id === change.id);
      const rest = items.filter((i) => i.id !== change.id);
      const at = rest.findIndex((i) => i.id === change.before);
      if (moved) rest.splice(at === -1 ? rest.length : at, 0, moved);
      return rest;
    }
  }
}

function checkRow(root: HTMLElement): HTMLButtonElement | undefined {
  return [...root.querySelectorAll<HTMLButtonElement>("button.card-row")].find(
    (b) => b.querySelector(".row-main")?.textContent === "Checklist",
  );
}

const rowSays = (root: HTMLElement) =>
  checkRow(root)?.querySelector(".row-meta")?.textContent;

function popup(root: HTMLElement): HTMLElement {
  const found = root.querySelector<HTMLElement>(".checklist[role=dialog]");
  if (!found) throw new Error("the checklist is not open");
  return found;
}

const texts = (root: HTMLElement) =>
  [...popup(root).querySelectorAll(".check-text")].map((t) => t.textContent);

async function type(
  el: HTMLInputElement | HTMLTextAreaElement,
  text: string,
): Promise<void> {
  el.value = text;
  el.dispatchEvent(new InputEvent("input", { bubbles: true }));
  await settle();
}

async function key(
  el: Element,
  name: string,
  mods: KeyboardEventInit = {},
): Promise<void> {
  el.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: name,
      code: name,
      bubbles: true,
      cancelable: true,
      ...mods,
    }),
  );
  await settle();
}

function editor(root: HTMLElement): HTMLTextAreaElement {
  const found = popup(root).querySelector("textarea");
  if (!found) throw new Error("nothing is being edited");
  return found;
}

const THREE = [item(1, "one"), item(2, "two", true), item(3, "three")];

async function openList(core: ReturnType<typeof checklistCore>) {
  const root = await renderApp(() => PROFILES, core.core);
  await open(root, "planner");
  checkRow(root)?.click();
  await settle();
  return root;
}

test("a Claude tab's row counts its own list, and other programs show none", async () => {
  const core = checklistCore(THREE);
  const root = await renderApp(() => PROFILES, core.core);

  await open(root, "planner");
  expect(rowSays(root)).toBe("1 of 3");
  await open(root, "coder");
  expect(rowSays(root)).toBe("Empty");
  for (const other of ["gravity", "codex", "shell"]) {
    await open(root, other);
    expect(root.querySelector(".panel .card")).not.toBeNull();
    expect(checkRow(root)).toBeUndefined();
  }
});

test("a change by Claude shows at once in the row and the open popup", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);

  await core.byClaude([
    ...THREE.map((i) => ({ ...i, done: true })),
    item(4, "four"),
  ]);
  expect(rowSays(root)).toBe("3 of 4");
  expect(texts(root)).toEqual(["one", "two", "three", "four"]);

  await core.byClaude([item(1, "another tab's")], 4);
  expect(texts(root)).toEqual(["one", "two", "three", "four"]);
});

test("the user adds, ticks, removes and clears, one small change at a time", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const add = popup(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  expect(document.activeElement).toBe(add);

  await type(add, "four");
  add.form?.requestSubmit();
  await settle();
  expect(add.value).toBe("");
  popup(root).querySelector<HTMLInputElement>("[data-item='1'] input")?.click();
  await settle();
  click(popup(root), "Remove three");
  await settle();
  click(popup(root), "Clear ticked");
  await settle();

  expect(core.changes).toEqual([
    { tab: 3, change: { kind: "add", text: "four" } },
    { tab: 3, change: { kind: "tick", id: 1, done: true } },
    { tab: 3, change: { kind: "remove", id: 3 } },
    { tab: 3, change: { kind: "clear", ids: [1, 2] } },
  ]);
  expect(texts(root)).toEqual(["four"]);
});

test("Alt+Up and Alt+Down move an item, and the focus stays with it", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const grip = () => button(popup(root), "Move three");
  grip().focus();

  await key(grip(), "ArrowUp", { altKey: true });
  await key(grip(), "ArrowUp", { altKey: true });
  await key(grip(), "ArrowUp", { altKey: true });
  await key(grip(), "ArrowDown", { altKey: true });

  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "move", id: 3, before: 2 },
    { kind: "move", id: 3, before: 1 },
    { kind: "move", id: 3, before: 2 },
  ]);
  expect(texts(root)).toEqual(["one", "three", "two"]);
  expect(document.activeElement).toBe(grip());
});

test("an item dragged by its grip lands where the line showed", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const rows = [...popup(root).querySelectorAll<HTMLElement>("[data-item]")];
  rows.forEach((row, i) => {
    row.getBoundingClientRect = () => new DOMRect(0, i * 20, 100, 20);
  });
  const grip = button(popup(root), "Move one");
  grip.setPointerCapture = () => {};
  grip.releasePointerCapture = () => {};
  const at = (type: string, y: number) => {
    grip.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        pointerId: 1,
        button: 0,
        buttons: type === "pointerup" ? 0 : 1,
        clientY: y,
      }),
    );
  };

  at("pointerdown", 10);
  at("pointermove", 55);
  await settle();
  expect(rows[2]?.classList.contains("drop-after")).toBe(true);
  at("pointerup", 55);
  await settle();

  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "move", id: 1, before: null },
  ]);
  expect(texts(root)).toEqual(["two", "three", "one"]);
});

test("what the user types stays, whatever Claude does to that item meanwhile", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  click(popup(root), "Edit three");
  await settle();
  const typing = editor(root);
  expect(document.activeElement).toBe(typing);
  await type(typing, "my words");

  await core.byClaude([
    item(1, "ONE"),
    item(3, "Claude's words"),
    item(4, "new"),
  ]);
  expect(editor(root)).toBe(typing);
  expect(typing.value).toBe("my words");
  expect(document.activeElement).toBe(typing);
  expect(popup(root).textContent).toContain("changed meanwhile");

  await core.byClaude([item(4, "new")]);
  expect(editor(root)).toBe(typing);
  expect(typing.value).toBe("my words");
  expect(document.activeElement).toBe(typing);
  expect(popup(root).textContent).toContain("Save adds it again");

  await key(typing, "Enter");
  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "add", text: "my words" },
  ]);
  expect(texts(root)).toEqual(["new", "my words"]);
});

test("a new item being typed stays while Claude changes the list", async () => {
  const core = checklistCore([]);
  const root = await openList(core);
  expect(popup(root).textContent).toContain("Nothing here yet");
  const add = popup(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, "half a tho");

  await core.byClaude(THREE);

  expect(add.isConnected).toBe(true);
  expect(add.value).toBe("half a tho");
  expect(document.activeElement).toBe(add);
});

test("Enter saves an edit and Escape drops it, with the popup still open", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  click(popup(root), "Edit one");
  await settle();
  await type(editor(root), "uno");
  await key(editor(root), "Enter");
  expect(texts(root)[0]).toBe("uno");
  expect(document.activeElement).toBe(button(popup(root), "Edit uno"));

  click(popup(root), "Edit two");
  await settle();
  await type(editor(root), "dos");
  await key(editor(root), "Escape");
  expect(texts(root)).toEqual(["uno", "two", "three"]);
  expect(core.changes).toHaveLength(1);
});

test("what is typed while an edit is being saved stays in the field", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  click(popup(root), "Edit three");
  await settle();
  const typing = editor(root);
  await type(typing, "three a");
  let written: () => void = () => undefined;
  core.hold(
    new Promise((resolve) => {
      written = resolve;
    }),
  );
  await key(typing, "Enter");
  await type(typing, "three a b");

  written();
  await settle();
  await settle();
  expect(editor(root)).toBe(typing);
  expect(typing.value).toBe("three a b");
  expect(popup(root).textContent).not.toContain("meanwhile");

  await key(typing, "Enter");
  await settle();
  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "edit", id: 3, text: "three a" },
    { kind: "edit", id: 3, text: "three a b" },
  ]);
  expect(texts(root)).toEqual(["one", "two", "three a b"]);
});

test("a refused change says why, keeps the text and puts the tick back", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  core.refuse("An item is at most 200 characters, and this one has 201.");
  const add = popup(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");

  await type(add, "long");
  add.form?.requestSubmit();
  await settle();
  expect(popup(root).querySelector("[role=alert]")?.textContent).toContain(
    "at most 200",
  );
  expect(add.value).toBe("long");

  const box = popup(root).querySelector<HTMLInputElement>(
    "[data-item='1'] input",
  );
  box?.click();
  await settle();
  expect(box?.checked).toBe(false);
});

test("Escape asks before it drops typed text, and else closes and gives the focus back", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const add = popup(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, "unsaved");

  press("Escape");
  await settle();
  click(popup(root), "Keep editing");
  await settle();
  expect(add.value).toBe("unsaved");

  await type(add, "");
  press("Escape");
  await settle();
  expect(root.querySelector(".checklist")).toBeNull();
});

test("markup in an item is only text", async () => {
  const text = '<img src=x onerror="alert(1)"><b>bold</b>';
  const root = await openList(checklistCore([item(1, text)]));

  expect(texts(root)).toEqual([text]);
  expect(popup(root).querySelector("img, b")).toBeNull();
});

test("with checklists off the row and the popup say so, and nothing can be typed", async () => {
  const off =
    "A newer Cerberus saved the checklists. Update Cerberus to use them.";
  const root = await openList(checklistCore([], { off }));

  expect(rowSays(root)).toBe("Off");
  expect(popup(root).textContent).toContain(off);
  expect(popup(root).querySelector("input, textarea")).toBeNull();
});

test("a file set aside is told in the popup", async () => {
  const notice =
    "The saved checklists could not be read, so they start empty. The old file is kept as checklists.json.bad.";
  const root = await openList(checklistCore([], { notice }));

  expect(popup(root).textContent).toContain(notice);
});

test("the row and the open popup change to the tab's new chat, without a half-typed edit", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const add = popup(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, "for whichever chat");
  click(popup(root), "Edit one");
  await settle();
  await type(editor(root), "the old chat's words");

  await core.otherChat([item(1, "the new chat's")]);

  expect(rowSays(root)).toBe("0 of 1");
  expect(texts(root)).toEqual(["the new chat's"]);
  expect(popup(root).querySelector("textarea")).toBeNull();
  expect(add.value).toBe("for whichever chat");
  expect(popup(root).contains(document.activeElement)).toBe(true);

  click(popup(root), "Edit the new chat's");
  await settle();
  expect(editor(root).value).toBe("the new chat's");
  await type(editor(root), "mine");
  await key(editor(root), "Enter");
  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "edit", id: 1, text: "mine" },
  ]);
});

test("a change sent as the chat changes is refused, says so and keeps the text", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const add = popup(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, "late");
  await core.otherChat([], false);

  add.form?.requestSubmit();
  await settle();

  expect(core.refused).toEqual([{ kind: "add", text: "late" }]);
  expect(core.changes).toEqual([]);
  expect(add.value).toBe("late");
  expect(popup(root).querySelector("[role=alert]")?.textContent).toContain(
    "another chat",
  );
});

test("an edit of the old chat's item that fails late says nothing on the new chat's list, a new item does", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  let answer: () => void = () => undefined;
  const slow = () =>
    new Promise<void>((resolve) => {
      answer = resolve;
    });
  core.hold(slow());
  core.refuse("The checklist could not be saved.");
  click(popup(root), "Edit one");
  await settle();
  await type(editor(root), "old words");
  await key(editor(root), "Enter");

  await core.otherChat([item(4, "the new chat's")]);
  answer();
  await settle();

  expect(core.changes).toHaveLength(1);
  expect(popup(root).querySelector("[role=alert]")).toBeNull();

  const add = popup(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  core.hold(slow());
  await type(add, "for any chat");
  add.form?.requestSubmit();
  await core.otherChat([]);
  answer();
  await settle();

  expect(add.value).toBe("for any chat");
  expect(popup(root).querySelector("[role=alert]")?.textContent).toContain(
    "could not be saved",
  );
});

test("an edit that adds its removed item again fails without a word on another chat's list", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  let answer: () => void = () => undefined;
  core.hold(
    new Promise<void>((resolve) => {
      answer = resolve;
    }),
  );
  core.refuse("The checklist could not be saved.");
  click(popup(root), "Edit one");
  await settle();
  await type(editor(root), "still wanted");
  await core.byClaude(THREE.slice(1));
  await key(editor(root), "Enter");
  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "add", text: "still wanted" },
  ]);

  await core.otherChat([item(4, "the new chat's")]);
  answer();
  await settle();

  expect(popup(root).querySelector("[role=alert]")).toBeNull();
});
