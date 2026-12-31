import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test, vi } from "vitest";

import type { Profiles } from "./accounts";
import type { CheckChange, CheckItem, Notes } from "./checklist";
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

afterEach(async () => {
  vi.useRealTimers();
  await cleanup();
});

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
  panel: { ...SAVED.panel, open: true, tab: "session" },
};

/** Stands in for the core's own way to name a text. */
const noted = (text: string): Notes => ({ text, version: `v:${text}` });

const item = (id: number, text: string, done = false): CheckItem => ({
  id,
  text,
  done,
});

/** An item with a label, since a short list without any has no filters. */
const tagged = (id: number, text: string, done = false): CheckItem => ({
  ...item(id, text, done),
  label: "x",
});

/** A core that keeps tab 3's list as the real one does, and lets a test change it as Claude would. */
function checklistCore(
  first: CheckItem[],
  view: { notice?: string; off?: string; notes?: string } = {},
) {
  let items = structuredClone(first);
  let list = 1;
  let notes = noted(view.notes ?? "");
  const written: string[] = [];
  let revision = PROFILES.revision;
  const changes: { tab: unknown; change: CheckChange }[] = [];
  const refused: CheckChange[] = [];
  let refuse: string | undefined;
  let held: Promise<void> | undefined;
  const tell = async (
    next: CheckItem[],
    id = 3,
    byChat: "checklist" | "notes" | null = null,
  ) => {
    if (id === 3) items = next;
    // The page keeps what it is sent, so each event is its own copy, as from the real core.
    await emitEvent("checklist", {
      tab: id,
      list: id === 3 ? list : 1,
      items: structuredClone(next),
      notes: id === 3 ? { ...notes } : noted(""),
      byChat,
    });
  };
  const byClaude = async (next: CheckItem[], id = 3) => {
    await tell(next, id, "checklist");
    await settle();
  };
  return {
    changes,
    refused,
    byClaude,
    /** The notes the core took from the page, in order. */
    written,
    /** Claude rewrites the notes. */
    notesByClaude: async (text: string) => {
      notes = noted(text);
      await tell(items, 3, "notes");
      await settle();
    },
    /** The tab moves on to another chat, as after `/clear` or `/resume`; `heard: false` is before the page knows. */
    otherChat: async (next: CheckItem[], heard = true, text = "") => {
      list += 1;
      items = next;
      notes = noted(text);
      if (heard) {
        await tell(next);
        await settle();
      }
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
      set_panel: (args: unknown) => ({
        ...PROFILES,
        panel: field(args, "panel") as Profiles["panel"],
        revision: (revision += 1),
      }),
      panel_changes: () => ({ kind: "notRepo" }),
      panel_skills: () => [],
      panel_connectors: () => ({ servers: [], unreadable: [] }),
      checklists_view: () => ({
        lists: {
          3: { list, items: structuredClone(items), notes: { ...notes } },
        },
        notice: view.notice ?? null,
        off: view.off ?? null,
      }),
      notes_change: async (args: unknown) => {
        if (
          field(args, "version") !== notes.version ||
          field(args, "list") !== list
        )
          throw new Error("The notes were changed meanwhile.");
        const asked = list;
        await held;
        if (refuse !== undefined) throw new Error(refuse);
        const next = noted(String(field(args, "text")));
        written.push(next.text);
        // The answer can come after the tab went on to another chat, whose notes these are not.
        if (list === asked) {
          notes = next;
          await tell(items);
        }
        return next.version;
      },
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

function edited(i: CheckItem, text = i.text, label = i.label): CheckItem {
  const { id, done } = i;
  return { id, text, done, ...(label ? { label } : {}) };
}

function applied(items: CheckItem[], change: CheckChange): CheckItem[] {
  switch (change.kind) {
    case "add":
      return [
        ...items,
        {
          ...item(Math.max(0, ...items.map((i) => i.id)) + 1, change.text),
          ...(change.label ? { label: change.label } : {}),
        },
      ];
    case "tick":
      return items.map((i) =>
        i.id === change.id ? { ...i, done: change.done } : i,
      );
    case "edit":
      return items.map((i) =>
        i.id === change.id ? edited(i, change.text, change.label) : i,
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

function cardOf(root: HTMLElement, id: string): HTMLElement | null {
  return root.querySelector<HTMLElement>(`.panel [data-card="${id}"]`);
}

/** What the card says at its end. */
const count = (root: HTMLElement) =>
  cardOf(root, "checklist")?.querySelector(".card-meta")?.textContent;

/** The words on the filters, each pressed one in brackets. */
const filters = (root: HTMLElement) =>
  [...list(root).querySelectorAll(".check-filters button")].map((chip) =>
    chip.getAttribute("aria-pressed") === "true"
      ? `[${chip.textContent}]`
      : chip.textContent,
  );

/** Presses the filter with this name, whatever its count. */
async function pick(root: HTMLElement, name: string): Promise<void> {
  const chips = list(root).querySelectorAll<HTMLButtonElement>(
    ".check-filters button",
  );
  const chip = [...chips].find((c) =>
    new RegExp(`^${name} \\d+$`).test(c.textContent),
  );
  if (!chip) throw new Error(`no ${name} filter`);
  chip.focus();
  chip.click();
  await settle();
}

/** The same for All, To do and Done alone. */
const shows = (root: HTMLElement) =>
  filters(root).filter((name) => /^\[?(All|To do|Done) /.test(name));

const box = (root: HTMLElement, id: number) =>
  list(root).querySelector<HTMLInputElement>(
    `[data-item='${String(id)}'] input`,
  );

async function addItem(root: HTMLElement, text: string): Promise<void> {
  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, text);
  add.form?.requestSubmit();
  await settle();
}

function list(root: HTMLElement): HTMLElement {
  const found = cardOf(root, "checklist");
  if (!found) throw new Error("no checklist");
  return found;
}

const texts = (root: HTMLElement) =>
  [...list(root).querySelectorAll(".check-words")].map((t) => t.textContent);

/** The words of each item with its label. */
const labelled = (root: HTMLElement) =>
  [...list(root).querySelectorAll(".check-text")].map((t) => t.textContent);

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

/** The field of the item being edited. */
function editor(root: HTMLElement): HTMLTextAreaElement {
  const found = list(root).querySelector("textarea");
  if (!found) throw new Error("nothing is being edited");
  return found;
}

const THREE = [item(1, "one"), item(2, "two", true), item(3, "three")];

async function openList(core: ReturnType<typeof checklistCore>) {
  const root = await renderApp(() => PROFILES, core.core);
  await open(root, "planner");
  return root;
}

test("a Claude tab's card counts its own list, and other programs show none", async () => {
  const core = checklistCore(THREE);
  const root = await renderApp(() => PROFILES, core.core);

  await open(root, "planner");
  expect(count(root)).toBe("1 of 3");
  await open(root, "coder");
  expect(count(root)).toBeUndefined();
  expect(cardOf(root, "checklist")).not.toBeNull();
  for (const other of ["codex", "shell"]) {
    await open(root, other);
    expect(root.querySelector(".panel .card")).not.toBeNull();
    expect(cardOf(root, "checklist")).toBeNull();
    expect(cardOf(root, "notes")).toBeNull();
  }
});

test("a change by Claude shows at once", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);

  await core.byClaude([
    ...THREE.map((i) => ({ ...i, done: true })),
    item(4, "four"),
  ]);
  expect(count(root)).toBe("3 of 4");
  expect(texts(root)).toEqual(["one", "two", "three", "four"]);

  await core.byClaude([item(1, "another tab's")], 4);
  expect(texts(root)).toEqual(["one", "two", "three", "four"]);
});

test("the user adds, ticks, removes and clears, one small change at a time", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  // The keyboard stays where it was until the user goes there.
  expect(document.activeElement).not.toBe(add);

  await type(add, "four");
  add.form?.requestSubmit();
  await settle();
  expect(add.value).toBe("");
  list(root).querySelector<HTMLInputElement>("[data-item='1'] input")?.click();
  await settle();
  click(list(root), "Remove three");
  await settle();
  click(list(root), "Clear 2 ticked");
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
  const grip = () => button(list(root), "Move three");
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
  const rows = [...list(root).querySelectorAll<HTMLElement>("[data-item]")];
  rows.forEach((row, i) => {
    row.getBoundingClientRect = () => new DOMRect(0, i * 20, 100, 20);
  });
  const grip = button(list(root), "Move one");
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
  click(list(root), "Edit three");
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
  expect(list(root).textContent).toContain("changed meanwhile");

  await core.byClaude([item(4, "new")]);
  expect(editor(root)).toBe(typing);
  expect(typing.value).toBe("my words");
  expect(document.activeElement).toBe(typing);
  expect(list(root).textContent).toContain("Save adds it again");

  await key(typing, "Enter");
  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "add", text: "my words" },
  ]);
  expect(texts(root)).toEqual(["new", "my words"]);
});

test("a new item being typed stays while Claude changes the list", async () => {
  const core = checklistCore([]);
  const root = await openList(core);
  expect(list(root).textContent).toContain("Nothing here yet");
  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  add.focus();
  await type(add, "half a tho");

  await core.byClaude(THREE);

  expect(add.isConnected).toBe(true);
  expect(add.value).toBe("half a tho");
  expect(document.activeElement).toBe(add);
});

test("Enter saves an edit and Escape drops it", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  click(list(root), "Edit one");
  await settle();
  await type(editor(root), "uno");
  await key(editor(root), "Enter");
  expect(texts(root)[0]).toBe("uno");
  expect(document.activeElement).toBe(button(list(root), "Edit uno"));

  click(list(root), "Edit two");
  await settle();
  await type(editor(root), "dos");
  await key(editor(root), "Escape");
  expect(texts(root)).toEqual(["uno", "two", "three"]);
  expect(core.changes).toHaveLength(1);
});

test("what is typed while an edit is being saved stays in the field", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  click(list(root), "Edit three");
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
  expect(list(root).textContent).not.toContain("meanwhile");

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
  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");

  await type(add, "long");
  add.form?.requestSubmit();
  await settle();
  expect(list(root).querySelector("[role=alert]")?.textContent).toContain(
    "at most 200",
  );
  expect(add.value).toBe("long");

  const box = list(root).querySelector<HTMLInputElement>(
    "[data-item='1'] input",
  );
  box?.click();
  await settle();
  expect(box?.checked).toBe(false);
});

test("what was typed and not added or saved is there again after another tab, the other cards and a closed panel", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const field = () =>
    list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!field()) throw new Error("no field");
  await type(field() as HTMLInputElement, "half a tho");
  click(list(root), "Edit two");
  await settle();
  await type(editor(root), "two and");

  await open(root, "coder");
  expect(field()?.value).toBe("");
  expect(list(root).querySelector("textarea")).toBeNull();
  await open(root, "planner");
  expect(field()?.value).toBe("half a tho");
  expect(editor(root).value).toBe("two and");

  click(root, "Project");
  await settle();
  click(root, "Session");
  await settle();
  expect(editor(root).value).toBe("two and");

  press("B", { ctrlKey: true, shiftKey: true });
  await settle();
  press("B", { ctrlKey: true, shiftKey: true });
  await settle();
  expect(field()?.value).toBe("half a tho");
  await key(editor(root), "Enter");
  expect(core.changes.at(-1)?.change).toEqual({
    kind: "edit",
    id: 2,
    text: "two and",
  });
});

test("an item saved while another tab is shown is not in the field again, and what was typed since is", async () => {
  for (const back of ["before", "after"]) {
    const core = checklistCore(THREE);
    const root = await openList(core);
    const done = slow(core);
    await addItem(root, "four");
    await open(root, "coder");
    if (back === "after") await done();
    await open(root, "planner");
    const add = list(root).querySelector<HTMLInputElement>(".check-add input");
    if (back === "before") {
      // Pressed once more, as nothing has happened yet.
      add?.form?.requestSubmit();
      await done();
    }

    expect(add?.value, back).toBe("");
    expect(core.changes, back).toHaveLength(1);
    expect(texts(root), back).toEqual(["one", "two", "three", "four"]);
    await cleanup();
  }

  const core = checklistCore([]);
  const root = await openList(core);
  const done = slow(core);
  await addItem(root, "one");
  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, "one more");
  await open(root, "coder");
  await done();
  await open(root, "planner");
  expect(
    list(root).querySelector<HTMLInputElement>(".check-add input")?.value,
  ).toBe("one more");
});

test("an edit saved while another tab is shown is over when the user is back", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  click(list(root), "Edit one");
  await settle();
  await type(editor(root), "still wanted");
  // Saving it adds the item again, so a second save would make two.
  await core.byClaude(THREE.slice(1));
  const done = slow(core);
  await key(editor(root), "Enter");

  await open(root, "coder");
  await done();
  await open(root, "planner");

  expect(list(root).querySelector("textarea")).toBeNull();
  expect(texts(root)).toEqual(["two", "three", "still wanted"]);
});

test("a change by Claude never takes the keyboard from somewhere else", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  box(root, 3)?.focus();
  box(root, 3)?.blur();
  await settle();

  await core.byClaude([item(1, "one")]);

  expect(document.activeElement).toBe(document.body);
});

test("a short list without labels has no filters, and a choice made elsewhere hides nothing in it", async () => {
  const eleven = Array.from({ length: 11 }, (_, i) =>
    item(i + 1, `item ${String(i + 1)}`, i === 0),
  );
  const core = checklistCore(eleven);
  const root = await openList(core);
  await pick(root, "Done");
  expect(texts(root)).toEqual(["item 1"]);

  await core.byClaude(eleven.slice(0, 10));

  expect(list(root).querySelector(".check-filters")).toBeNull();
  expect(texts(root)).toHaveLength(10);
});

test("markup in an item is only text", async () => {
  const text = '<img src=x onerror="alert(1)"><b>bold</b>';
  const root = await openList(checklistCore([item(1, text)]));

  expect(texts(root)).toEqual([text]);
  expect(list(root).querySelector("img, b")).toBeNull();
});

test("with checklists off the card says so, and nothing can be typed", async () => {
  const off =
    "A newer Cerberus saved the checklists. Update Cerberus to use them.";
  const root = await openList(checklistCore([], { off }));

  expect(count(root)).toBe("Off");
  expect(list(root).textContent).toContain(off);
  expect(list(root).querySelector("input, textarea")).toBeNull();
});

test("a file set aside is told in the card", async () => {
  const notice =
    "The saved checklists could not be read, so they start empty. The old file is kept as checklists.json.bad.";
  const root = await openList(checklistCore([], { notice }));

  expect(list(root).textContent).toContain(notice);
});

test("the card changes to the tab's new chat, without a half-typed edit", async () => {
  const core = checklistCore(THREE);
  const root = await openList(core);
  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, "for whichever chat");
  click(list(root), "Edit one");
  await settle();
  await type(editor(root), "the old chat's words");

  await core.otherChat([item(1, "the new chat's")]);

  expect(count(root)).toBe("0 of 1");
  expect(texts(root)).toEqual(["the new chat's"]);
  expect(list(root).querySelector("textarea")).toBeNull();
  expect(add.value).toBe("for whichever chat");
  expect(list(root).contains(document.activeElement)).toBe(true);

  click(list(root), "Edit the new chat's");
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
  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  await type(add, "late");
  await core.otherChat([], false);

  add.form?.requestSubmit();
  await settle();

  expect(core.refused).toEqual([{ kind: "add", text: "late" }]);
  expect(core.changes).toEqual([]);
  expect(add.value).toBe("late");
  expect(list(root).querySelector("[role=alert]")?.textContent).toContain(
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
  click(list(root), "Edit one");
  await settle();
  await type(editor(root), "old words");
  await key(editor(root), "Enter");

  await core.otherChat([item(4, "the new chat's")]);
  answer();
  await settle();

  expect(core.changes).toHaveLength(1);
  expect(list(root).querySelector("[role=alert]")).toBeNull();

  const add = list(root).querySelector<HTMLInputElement>(".check-add input");
  if (!add) throw new Error("no field");
  core.hold(slow());
  await type(add, "for any chat");
  add.form?.requestSubmit();
  await core.otherChat([]);
  answer();
  await settle();

  expect(add.value).toBe("for any chat");
  expect(list(root).querySelector("[role=alert]")?.textContent).toContain(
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
  click(list(root), "Edit one");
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

  expect(list(root).querySelector("[role=alert]")).toBeNull();
});

/** Two open and two ticked, with two labels among them. */
const MIXED: CheckItem[] = [
  { ...item(1, "one"), label: "bug" },
  item(2, "two", true),
  { ...item(3, "three"), label: "to test" },
  { ...item(4, "four", true), label: "bug" },
];

test("All, To do and Done show their items, and the card still counts the whole list", async () => {
  const root = await openList(
    checklistCore([tagged(1, "a"), tagged(2, "b", true)]),
  );
  expect(shows(root)).toEqual(["[All 2]", "To do 1", "Done 1"]);

  await pick(root, "To do");
  expect(shows(root)).toEqual(["All 2", "[To do 1]", "Done 1"]);
  expect(texts(root)).toEqual(["a"]);
  await pick(root, "Done");
  expect(texts(root)).toEqual(["b"]);

  expect(count(root)).toBe("1 of 2");
  const group = list(root).querySelector("[role=group]");
  expect(group?.getAttribute("aria-label")).toBe("Show");
});

test("the choice stays for every list while Cerberus runs, and an empty list shows none", async () => {
  const core = checklistCore([tagged(1, "a"), tagged(2, "b", true)]);
  const root = await openList(core);
  await pick(root, "Done");

  await open(root, "coder");
  expect(list(root).querySelector(".check-filters")).toBeNull();
  await core.byClaude([tagged(7, "open"), tagged(8, "ticked", true)], 4);

  expect(shows(root)).toEqual(["All 2", "To do 1", "[Done 1]"]);
  expect(texts(root)).toEqual(["ticked"]);
});

test("with nothing to show it says so with the other count", async () => {
  const core = checklistCore([tagged(1, "a", true), tagged(2, "b", true)]);
  const root = await openList(core);
  await pick(root, "To do");
  const said = () => list(root).querySelector(".note")?.textContent;
  expect(said()).toBe("Nothing left to do. 2 done.");

  await core.byClaude([{ ...item(1, "a"), label: "bug" }, tagged(2, "b")]);
  await pick(root, "Done");
  expect(said()).toBe("Nothing done yet. 2 to do.");
  await pick(root, "bug");
  expect(said()).toBe("Nothing done in “bug” yet. 1 to do.");
});

test("an item ticked under To do goes at once, and the focus to the next one", async () => {
  const core = checklistCore([tagged(1, "a"), tagged(2, "b"), tagged(3, "c")]);
  const root = await openList(core);
  await pick(root, "To do");

  box(root, 2)?.focus();
  box(root, 2)?.click();
  await settle();
  expect(texts(root)).toEqual(["a", "c"]);
  expect(document.activeElement).toBe(box(root, 3));

  box(root, 3)?.click();
  await settle();
  expect(document.activeElement).toBe(box(root, 1));
  box(root, 1)?.click();
  await settle();
  expect(document.activeElement).toBe(
    list(root).querySelector(".check-add input"),
  );
});

test("an item being edited stays while Claude ticks it, until the edit ends", async () => {
  const core = checklistCore([tagged(1, "a"), tagged(2, "b"), tagged(3, "c")]);
  const root = await openList(core);
  await pick(root, "To do");
  click(list(root), "Edit b");
  await settle();
  const typing = editor(root);
  await type(typing, "b!");

  await core.byClaude([tagged(1, "a"), tagged(2, "b", true), tagged(3, "c")]);
  expect(editor(root)).toBe(typing);
  expect(document.activeElement).toBe(typing);

  await key(typing, "Enter");
  expect(core.changes.at(-1)?.change).toEqual({
    kind: "edit",
    id: 2,
    text: "b!",
  });
  expect(texts(root)).toEqual(["a", "c"]);
  expect(document.activeElement).toBe(button(list(root), "Edit c"));
});

test("an item added under Done is seen under To do", async () => {
  const core = checklistCore([tagged(1, "a", true)]);
  const root = await openList(core);
  await pick(root, "Done");
  core.refuse("not saved");
  await addItem(root, "new");
  expect(shows(root)).toContain("[Done 1]");

  core.refuse(undefined);
  await addItem(root, "new");
  expect(shows(root)).toEqual(["All 2", "[To do 1]", "Done 1"]);
  expect(texts(root)).toEqual(["new"]);

  await pick(root, "All");
  await addItem(root, "more");
  expect(shows(root)).toContain("[All 3]");
});

test("a move while filtered keeps the hidden items in their order", async () => {
  const hidden = (id: number) => tagged(id, `hidden ${String(id)}`, true);
  const core = checklistCore([
    hidden(1),
    tagged(2, "a"),
    hidden(3),
    tagged(4, "b"),
    hidden(5),
    tagged(6, "c"),
    hidden(7),
  ]);
  const root = await openList(core);
  await pick(root, "To do");
  const grip = (name: string) => button(list(root), `Move ${name}`);
  const alt = { altKey: true };

  await key(grip("c"), "ArrowUp", alt);
  expect(texts(root)).toEqual(["a", "c", "b"]);
  await key(grip("a"), "ArrowDown", alt);
  expect(texts(root)).toEqual(["c", "a", "b"]);
  // To the end of what is shown, which is not the end of the list.
  await key(grip("a"), "ArrowDown", alt);
  expect(texts(root)).toEqual(["c", "b", "a"]);
  await key(grip("a"), "ArrowDown", alt);

  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "move", id: 6, before: 4 },
    { kind: "move", id: 2, before: 4 },
    { kind: "move", id: 2, before: 5 },
  ]);
  await pick(root, "All");
  expect(texts(root).filter((t) => t.startsWith("hidden"))).toEqual([
    "hidden 1",
    "hidden 3",
    "hidden 5",
    "hidden 7",
  ]);
});

test("clearing says how many and takes the ticked ones that are out of view too", async () => {
  const core = checklistCore(MIXED);
  const root = await openList(core);
  await pick(root, "To do");

  click(list(root), "Clear 2 ticked");
  await settle();

  expect(core.changes.at(-1)?.change).toEqual({ kind: "clear", ids: [2, 4] });
});

test("labels in use are filters of their own, one at a time and together with the others", async () => {
  const core = checklistCore(MIXED);
  const root = await openList(core);
  expect(labelled(root)).toEqual([
    "one bug",
    "two",
    "three to test",
    "four bug",
  ]);
  expect(filters(root)).toEqual([
    "[All 4]",
    "To do 2",
    "Done 2",
    "bug 2",
    "to test 1",
  ]);

  await pick(root, "bug");
  expect(labelled(root)).toEqual(["one bug", "four bug"]);
  await pick(root, "To do");
  expect(labelled(root)).toEqual(["one bug"]);
  // Each number is what a press would show.
  expect(filters(root)).toEqual([
    "All 2",
    "[To do 1]",
    "Done 1",
    "[bug 1]",
    "to test 1",
  ]);
  await pick(root, "to test");
  expect(labelled(root)).toEqual(["three to test"]);
  await pick(root, "to test");
  expect(labelled(root)).toEqual(["one bug", "three to test"]);
});

test("a chosen label goes to what is added, and is dropped with its last item", async () => {
  const core = checklistCore(MIXED);
  const root = await openList(core);
  await pick(root, "to test");
  await addItem(root, "new");
  expect(core.changes.at(-1)?.change).toEqual({
    kind: "add",
    text: "new",
    label: "to test",
  });

  const without = MIXED.filter((i) => i.label !== "to test");
  await core.byClaude(without);
  expect(filters(root)).toEqual(["[All 3]", "To do 1", "Done 2", "bug 2"]);
  // The label coming back chooses nothing.
  await core.byClaude(MIXED);
  expect(texts(root)).toHaveLength(4);

  await pick(root, "bug");
  await core.otherChat([
    { ...item(9, "the new chat's"), label: "bug" },
    item(10, "x"),
  ]);
  expect(texts(root)).toHaveLength(2);
});

test("a label is given, changed and taken off where the item is edited", async () => {
  const core = checklistCore(MIXED);
  const root = await openList(core);
  const edit = async (name: string, label: string, text?: string) => {
    click(list(root), `Edit ${name}`);
    await settle();
    const input = list(root).querySelector<HTMLInputElement>(
      "input[aria-label=Label]",
    );
    if (!input) throw new Error("no label field");
    await type(input, label);
    if (text !== undefined) await type(editor(root), text);
    await key(input, "Enter");
    return core.changes.at(-1)?.change;
  };

  expect(await edit("two", "question")).toEqual({
    kind: "edit",
    id: 2,
    label: "question",
  });
  expect(await edit("one", "", "uno")).toEqual({
    kind: "edit",
    id: 1,
    text: "uno",
    label: "",
  });
  expect(labelled(root)).toEqual([
    "uno",
    "two question",
    "three to test",
    "four bug",
  ]);
  expect(core.changes).toHaveLength(2);
});

test("with only the label edited, words Claude wrote meanwhile stay", async () => {
  const core = checklistCore([item(1, "a")]);
  const root = await openList(core);
  click(list(root), "Edit a");
  await settle();
  const input = list(root).querySelector<HTMLInputElement>(
    "input[aria-label=Label]",
  );
  if (!input) throw new Error("no label field");
  await type(input, "bug");
  await core.byClaude([item(1, "Claude's words")]);

  await key(input, "Enter");

  expect(core.changes.map((c) => c.change)).toEqual([
    { kind: "edit", id: 1, label: "bug" },
  ]);
});

test("an item that is saved late leaves a filter chosen since, and another chat's list, as they are", async () => {
  for (const other of [false, true]) {
    const core = checklistCore([tagged(1, "a", true)]);
    const root = await openList(core);
    let written: () => void = () => undefined;
    core.hold(
      new Promise((resolve) => {
        written = resolve;
      }),
    );
    await pick(root, other ? "Done" : "All");
    await addItem(root, "new");
    if (other) await core.otherChat([tagged(5, "b", true)]);
    else await pick(root, "Done");

    written();
    await settle();
    await settle();

    const chosen = shows(root).find((f) => f.startsWith("["));
    expect(chosen, `another chat: ${String(other)}`).toContain("Done");
    await pick(root, "All");
    await cleanup();
  }
});

function notes(root: HTMLElement): HTMLTextAreaElement {
  const found = cardOf(root, "notes")?.querySelector("textarea");
  if (!found) throw new Error("no notes field");
  return found;
}

/** Closing or reopening a tab takes several calls to the core. */
async function settleAll(): Promise<void> {
  for (let i = 0; i < 6; i += 1) await settle();
}

/** Opens the planner on a clock that only `saved` moves on. */
async function openNotes(core: ReturnType<typeof checklistCore>) {
  const root = await openList(core);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  return root;
}

/** Past the pause after which typed notes are saved. */
async function saved(): Promise<void> {
  vi.advanceTimersByTime(450);
  await settle();
}

/** A slow save, and what ends it. */
function slow(core: ReturnType<typeof checklistCore>): () => Promise<void> {
  let done: () => void = () => undefined;
  core.hold(
    new Promise((resolve) => {
      done = resolve;
    }),
  );
  return async () => {
    done();
    await settle();
  };
}

/** The words of the newer notes on offer. */
const offered = (root: HTMLElement) =>
  cardOf(root, "notes")?.querySelector("pre")?.textContent;

test("notes are saved while they are typed, once the typing pauses", async () => {
  const core = checklistCore([]);
  const root = await openNotes(core);
  expect(notes(root).placeholder).toBe(
    "Notes for this chat. Claude gets them again after each compaction.",
  );

  await type(notes(root), "- cents");
  await type(notes(root), "- cents everywhere");
  expect(core.written).toEqual([]);
  await saved();
  await type(notes(root), "- cents everywhere\n- no");
  await saved();

  expect(core.written).toEqual([
    "- cents everywhere",
    "- cents everywhere\n- no",
  ]);
  expect(offered(root)).toBeUndefined();
});

test("Claude's notes show at once while the user isn't typing there", async () => {
  const core = checklistCore([], { notes: "one" });
  const root = await openNotes(core);
  expect(notes(root).value).toBe("one");

  await core.notesByClaude("one\ntwo");

  expect(notes(root).value).toBe("one\ntwo");
  expect(offered(root)).toBeUndefined();
});

test("while the user types, Claude's notes are offered and nobody's words go", async () => {
  for (const mine of [true, false]) {
    const core = checklistCore([], { notes: "one" });
    const root = await openNotes(core);
    notes(root).focus();
    await type(notes(root), "one and mine");

    await core.notesByClaude("one and Claude's");
    await saved();

    expect(notes(root).value).toBe("one and mine");
    expect(offered(root)).toBe("one and Claude's");
    expect(core.written).toEqual([]);

    click(root, mine ? "Keep mine" : "Use these");
    await settle();
    const left = mine ? "one and mine" : "one and Claude's";
    expect(notes(root).value).toBe(left);
    expect(core.written).toEqual(mine ? [left] : []);
    expect(offered(root)).toBeUndefined();
    vi.useRealTimers();
    await cleanup();
  }
});

test("what is typed while notes are being saved is saved next, and is no clash", async () => {
  const core = checklistCore([]);
  const root = await openNotes(core);
  const done = slow(core);
  await type(notes(root), "a");
  await saved();
  await type(notes(root), "a b");
  await done();
  expect(offered(root)).toBeUndefined();
  await saved();

  expect(core.written).toEqual(["a", "a b"]);
  expect(notes(root).value).toBe("a b");
});

test("leaving the tab saves the notes at once, and what can't be saved is there again", async () => {
  const core = checklistCore([]);
  const root = await openNotes(core);
  await type(notes(root), "quick");
  await open(root, "coder");
  expect(core.written).toEqual(["quick"]);
  expect(notes(root).value).toBe("");

  await open(root, "planner");
  core.refuse("This could not be saved: disk full.");
  await type(notes(root), "quick and lost?");
  await open(root, "coder");
  await open(root, "planner");
  expect(notes(root).value).toBe("quick and lost?");
  await saved();
  expect(cardOf(root, "notes")?.textContent).toContain("disk full");

  core.refuse(undefined);
  notes(root).dispatchEvent(new Event("blur"));
  await settle();
  expect(core.written).toEqual(["quick", "quick and lost?"]);
  expect(cardOf(root, "notes")?.querySelector("[role=alert]")).toBeNull();
});

test("notes that are too long say by how much and wait in the field", async () => {
  const core = checklistCore([]);
  const root = await openNotes(core);

  await type(notes(root), "é".repeat(4003));
  await saved();
  expect(core.written).toEqual([]);
  expect(cardOf(root, "notes")?.textContent).toContain("3 too many");

  await type(notes(root), "é".repeat(4000));
  await saved();
  expect(core.written).toHaveLength(1);
});

test("after /clear the field shows the new chat's notes, and typed words are not lost to it", async () => {
  const core = checklistCore([], { notes: "old" });
  const root = await openNotes(core);
  await core.otherChat([]);
  expect(notes(root).value).toBe("");

  await type(notes(root), "for the new one");
  await core.otherChat([], true, "a third chat's");
  expect(notes(root).value).toBe("for the new one");
  expect(offered(root)).toBe("a third chat's");
});

test("words typed for a chat the tab has left are saved to no other one unless the user says so", async () => {
  for (const mine of [true, false]) {
    const core = checklistCore([]);
    const root = await openNotes(core);
    await type(notes(root), "for the first chat");
    // Both have no notes, so nothing but the list tells them apart.
    await core.otherChat([]);
    await saved();
    await open(root, "coder");
    await open(root, "planner");
    await saved();

    expect(core.written).toEqual([]);
    expect(notes(root).value).toBe("for the first chat");
    expect(cardOf(root, "notes")?.textContent).toContain(
      "went on to another chat before your text was saved",
    );
    expect(offered(root)).toBe("(empty)");

    click(root, mine ? "Keep mine" : "Use these");
    await settle();
    expect(core.written).toEqual(mine ? ["for the first chat"] : []);
    expect(notes(root).value).toBe(mine ? "for the first chat" : "");
    expect(offered(root)).toBeUndefined();
    vi.useRealTimers();
    await cleanup();
  }
});

test("a chat that changes while its notes are being saved leaves them with the first one", async () => {
  const core = checklistCore([]);
  const root = await openNotes(core);
  const done = slow(core);
  await type(notes(root), "a");
  await saved();
  await type(notes(root), "a b");
  await core.otherChat([], true, "the second's");
  await done();
  await saved();

  expect(core.written).toEqual(["a"]);
  expect(notes(root).value).toBe("a b");
  expect(offered(root)).toBe("the second's");
});

test("a save that ends after the card is gone and back is no clash, and what was typed since follows", async () => {
  const core = checklistCore([]);
  const root = await openNotes(core);
  const done = slow(core);
  await type(notes(root), "a");
  await saved();
  await type(notes(root), "a b");
  await open(root, "coder");
  await open(root, "planner");
  expect(notes(root).value).toBe("a b");
  await done();
  expect(offered(root)).toBeUndefined();
  await saved();

  expect(core.written).toEqual(["a", "a b"]);
  expect(notes(root).value).toBe("a b");
});

test("a choice not made yet is asked again after another tab, and nothing is saved before it", async () => {
  const core = checklistCore([], { notes: "one" });
  const root = await openNotes(core);
  await type(notes(root), "mine");
  await core.notesByClaude("");
  // Back to the words it started from, which are not saved any more.
  await type(notes(root), "one");

  await open(root, "coder");
  await open(root, "planner");
  expect(offered(root)).toBe("(empty)");
  await saved();
  expect(notes(root).value).toBe("one");
  expect(core.written).toEqual([]);

  click(root, "Keep mine");
  await settle();
  expect(core.written).toEqual(["one"]);
  expect(offered(root)).toBeUndefined();
});

test("Keep mine saves the user's words also when they are the ones from before Claude's", async () => {
  const core = checklistCore([], { notes: "one" });
  const root = await openNotes(core);
  await type(notes(root), "mine");
  await core.notesByClaude("Claude's");
  await type(notes(root), "one");

  click(root, "Keep mine");
  await settle();

  expect(core.written).toEqual(["one"]);
  expect(notes(root).value).toBe("one");
});

test("a tab closed right after a word tells the core so once the word is saved", async () => {
  const core = checklistCore([]);
  const order: string[] = [];
  const root = await renderApp(() => PROFILES, {
    ...core.core,
    notes_change: async (args: unknown) => {
      const version = await core.core.notes_change(args);
      order.push("notes");
      return version;
    },
    tree_save: () => {
      order.push("tabs");
    },
  });
  await open(root, "planner");
  order.length = 0;
  const done = slow(core);
  await type(notes(root), "last words");

  press("W", { ctrlKey: true, shiftKey: true });
  await settle();
  await settle();
  expect(cardOf(root, "notes")?.textContent).not.toContain("last words");
  expect(order).toEqual([]);
  await done();

  expect(core.written).toEqual(["last words"]);
  expect(order).toEqual(["notes", "tabs"]);
});

test("a tab closed while a save runs is gone only once the words typed since are saved too", async () => {
  const core = checklistCore([]);
  const saves: number[] = [];
  const root = await renderApp(() => PROFILES, {
    ...core.core,
    tree_save: () => {
      saves.push(core.written.length);
    },
  });
  await open(root, "planner");
  saves.length = 0;
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  const done = slow(core);
  await type(notes(root), "a");
  await saved();
  await type(notes(root), "a b");

  press("W", { ctrlKey: true, shiftKey: true });
  await settle();
  await done();

  expect(core.written).toEqual(["a", "a b"]);
  expect(saves).toEqual([2]);
});

test("a tab reopened after it closed with notes that couldn't be saved has them again", async () => {
  const long = "x".repeat(4001);
  for (const why of [
    "too long",
    "a failed save",
    "a choice",
    "a choice about the words it started from",
    "another chat",
  ]) {
    const choice = why.startsWith("a choice");
    const core = checklistCore([], { notes: "one" });
    const root = await renderApp(() => PROFILES, {
      ...core.core,
      closed_tab_open_in: () => null,
      tab_bring_back: async () => {
        // The chat goes along, so its notes are the new tab's.
        await emitEvent("checklist", {
          tab: 8,
          list: 1,
          items: [],
          notes: noted(choice ? "Claude's" : "one"),
        });
        return { kind: "here", ended: false };
      },
    });
    await open(root, "planner");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    if (why === "a failed save") core.refuse("This could not be saved.");
    let words = why === "too long" ? long : "one and mine";
    await type(notes(root), words);
    if (choice) await core.notesByClaude("Claude's");
    if (why === "a choice about the words it started from") {
      words = "one";
      await type(notes(root), words);
    }
    // With the same notes, so only the chat tells them apart.
    if (why === "another chat") await core.otherChat([], true, "one");
    press("W", { ctrlKey: true, shiftKey: true });
    await settleAll();
    expect(core.written, why).toEqual([]);

    core.refuse(undefined);
    press("Z", { ctrlKey: true, shiftKey: true });
    await settleAll();

    expect(notes(root).value, why).toBe(words);
    expect(offered(root), why).toBe(
      choice ? "Claude's" : why === "another chat" ? "one" : undefined,
    );
    await saved();
    expect(core.written, why).toEqual(why === "a failed save" ? [words] : []);
    vi.useRealTimers();
    await cleanup();
  }
});

test("the core hears that what is typed is saved, so it can end the app", async () => {
  const core = checklistCore([]);
  const answers: unknown[] = [];
  const root = await renderApp(() => PROFILES, {
    ...core.core,
    typed_saved: (args: unknown) => {
      answers.push([args, core.written.length]);
    },
  });
  await open(root, "planner");
  const done = slow(core);
  await type(notes(root), "last words");

  await emitEvent("save-typed", 7);
  await settle();
  expect(answers).toEqual([]);
  await type(notes(root), "last words, and more");
  await done();

  expect(core.written).toEqual(["last words", "last words, and more"]);
  expect(answers).toEqual([[{ save: 7 }, 2]]);
});

test("Claude taking its change back ends the question and saves the user's words", async () => {
  const core = checklistCore([], { notes: "one" });
  const root = await openNotes(core);
  await type(notes(root), "mine");
  await core.notesByClaude("two");
  await saved();
  expect(offered(root)).toBe("two");

  await core.notesByClaude("one");
  expect(offered(root)).toBeUndefined();
  await saved();

  expect(core.written).toEqual(["mine"]);
});

test("the first word of a tab's core is no change of its empty notes", async () => {
  const core = checklistCore([]);
  const root = await openNotes(core);
  await open(root, "coder");
  await type(notes(root), "early");

  await emitEvent("checklist", {
    tab: 4,
    list: 0,
    items: [item(9, "an item")],
    notes: noted(""),
  });
  await settle();

  expect(list(root).textContent).toContain("an item");
  expect(offered(root)).toBeUndefined();
});

const sessionTab = (root: HTMLElement) => {
  const tab = root.querySelector<HTMLElement>('[data-panel-tab="session"]');
  if (!tab) throw new Error("no Session tab");
  return tab;
};

/** What the dot on Session says; `undefined` without one. */
const dotSays = (root: HTMLElement) =>
  sessionTab(root).querySelector(".panel-dot")?.getAttribute("aria-label") ??
  undefined;

test("Session has a dot from a change by Claude until it is opened, and none for what was there before", async () => {
  const core = checklistCore([item(1, "one")], { notes: "- cents" });
  const root = await openList(core);
  click(root, "Project");
  expect(dotSays(root), "open items and notes alone").toBeUndefined();
  expect(sessionTab(root).title).toBe("What belongs to this chat (Alt+2)");

  await core.byClaude([item(1, "one", true)]);
  expect(dotSays(root)).toBe("Claude changed the checklist");
  await core.notesByClaude("- euros");
  const both = "Claude changed the checklist and the notes";
  expect(dotSays(root)).toBe(both);
  expect(sessionTab(root).title).toBe(`${both} (Alt+2)`);

  sessionTab(root).click();
  expect(dotSays(root)).toBeUndefined();
  await core.byClaude([]);
  click(root, "Project");
  expect(dotSays(root), "seen, also what came meanwhile").toBeUndefined();
});

test("showing a tab with Session open takes its dot away", async () => {
  const core = checklistCore([]);
  const root = await openList(core);
  await open(root, "coder");
  await core.byClaude([item(1, "one")]);
  click(root, "Project");
  await open(root, "planner");
  expect(dotSays(root)).toBe("Claude changed the checklist");

  await open(root, "coder");
  expect(dotSays(root), "another tab's").toBeUndefined();
  sessionTab(root).click();
  await open(root, "planner");
  click(root, "Project");
  expect(dotSays(root)).toBeUndefined();
});

test("the user's own changes set no dot, and neither does another chat or a list that comes back", async () => {
  const core = checklistCore([item(1, "one")], { notes: "one" });
  const root = await openNotes(core);
  await addItem(root, "two");
  await type(notes(root), "mine");
  // Saved a moment after the last key, so the core's word on it comes with Project open.
  click(root, "Project");
  await saved();
  expect(core.written).toEqual(["mine"]);
  expect(dotSays(root)).toBeUndefined();

  await core.byClaude([]);
  expect(dotSays(root)).toBeDefined();
  await core.otherChat([item(5, "five")], true, "- pounds");
  expect(dotSays(root)).toBeUndefined();
});

test("Claude's rewrite over notes that were still being typed sets the dot, and the words stay", async () => {
  const core = checklistCore([], { notes: "one" });
  const root = await openNotes(core);
  await type(notes(root), "mine");
  core.refuse("This could not be saved.");
  click(root, "Project");
  await settle();
  await core.notesByClaude("Claude's");
  expect(dotSays(root)).toBe("Claude changed the notes");

  sessionTab(root).click();
  await settle();
  expect(dotSays(root)).toBeUndefined();
  expect(notes(root).value).toBe("mine");
  expect(offered(root)).toBe("Claude's");
});

test("a card that was moved to Project sets no dot on Session", async () => {
  const core = checklistCore([]);
  const panel = { ...PROFILES.panel, moved: ["checklist" as const] };
  const root = await renderApp(() => ({ ...PROFILES, panel }), core.core);
  await open(root, "planner");
  click(root, "Project");

  await core.byClaude([item(1, "one")]);
  expect(dotSays(root)).toBeUndefined();
  await core.notesByClaude("- cents");
  expect(dotSays(root)).toBe("Claude changed the notes");
});

test("Gemini's change is told as Gemini's", async () => {
  const root = await renderApp(() => PROFILES, checklistCore([]).core);
  await open(root, "gravity");
  click(root, "Project");
  await emitEvent("checklist", {
    tab: 5,
    list: 0,
    items: [item(1, "one")],
    notes: noted(""),
    byChat: "checklist",
  });
  await settle();
  expect(dotSays(root)).toBe("Gemini changed the checklist");
});

test("with checklists off the notes say so too", async () => {
  const root = await openList(checklistCore([], { off: "Off for a reason." }));

  expect(cardOf(root, "notes")?.textContent).toContain("Off for a reason.");
  expect(cardOf(root, "notes")?.querySelector("textarea")).toBeNull();
});

test("an Antigravity tab has both cards, and types notes its chat isn't given for the user to send", async () => {
  const core = checklistCore([]);
  const writes: string[] = [];
  const root = await renderApp(() => PROFILES, {
    ...core.core,
    pty_write: (args: unknown) => {
      writes.push(String(field(args, "data")));
    },
  });
  await open(root, "gravity");
  expect(notes(root).placeholder).toContain("Gemini gets them again");
  expect(list(root).textContent).not.toContain("Claude");
  expect(list(root).textContent).toContain(
    "ask Gemini to. Antigravity asks you first, for each tool",
  );

  const shown = { list: 1, items: [], notes: noted("- cents\n- euros") };
  await emitEvent("checklist", { tab: 5, ...shown, byHand: false });
  await settle();
  expect(cardOf(root, "notes")?.textContent).not.toContain("Type into chat");
  await emitEvent("checklist", { tab: 5, ...shown, byHand: true });
  await settle();

  expect(cardOf(root, "notes")?.textContent).toContain(
    "Gemini doesn't get these by itself here.",
  );
  // The same older agy has no tools for the list.
  expect(list(root).textContent).toContain("Nothing here yet.");
  expect(list(root).textContent).not.toContain("Gemini");
  click(root, "Type into chat");
  await settle();
  expect(writes).toEqual([
    "\x1b[200~Notes for this chat:\n- cents\n- euros\x1b[201~",
  ]);

  // What the field shows, also while it is still being saved.
  await type(notes(root), "- pounds");
  click(root, "Type into chat");
  await settle();
  expect(writes.at(-1)).toContain("\n- pounds\x1b[201~");
});
