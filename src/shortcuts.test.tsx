import { mockIPC } from "@tauri-apps/api/mocks";
import { createRoot, createSignal } from "solid-js";
import { afterEach, expect, test } from "vitest";

import type { Profiles } from "./accounts";
import {
  button,
  cleanup,
  click,
  field,
  openSettings,
  press,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import { rebind, type SavedShortcuts, type Shortcut } from "./keys";
import { createShortcutKeys } from "./shortcutKeys";

afterEach(cleanup);

const SHEET = { code: "Slash", ctrlKey: true, shiftKey: true };
const CTRL_SHIFT = { ctrlKey: true, shiftKey: true };

/** The app over a core that keeps what is saved, with the sheet open. */
async function start(
  shortcuts?: SavedShortcuts,
  held: () => Promise<void> = () => Promise.resolve(),
) {
  let now: Profiles = { ...SAVED, shortcuts };
  const saves: unknown[] = [];
  const pty = ptyCore();
  const failing = { on: false };
  const root = await renderApp(() => now, {
    ...pty.core,
    set_shortcuts: async (args) => {
      await held();
      if (failing.on) throw new Error("disk full");
      const saved = field(args, "shortcuts") as SavedShortcuts;
      saves.push(saved);
      now = { ...now, shortcuts: saved, revision: now.revision + 1 };
      return now;
    },
  });
  const openSheet = async () => {
    click(root, "Settings menu");
    [...root.querySelectorAll<HTMLElement>("[role=menuitem]")]
      .find((i) => i.textContent.startsWith("Keyboard shortcuts"))
      ?.click();
    await settle();
  };
  await openSheet();
  return { root, saves, pty, failing, openSheet };
}

function rowOf(root: HTMLElement, does: string): HTMLElement {
  const dt = [...root.querySelectorAll(".sheet dt")].find(
    (el) => el.textContent === does,
  );
  const dd = dt?.nextElementSibling;
  if (!(dd instanceof HTMLElement)) throw new Error(`no ${does} row`);
  return dd;
}

function keysIn(root: HTMLElement, does: string): string[] {
  return [...rowOf(root, does).querySelectorAll(".key-button")].map(
    (b) => b.textContent,
  );
}

function noteIn(root: HTMLElement): string | undefined {
  return root.querySelector(".key-note")?.textContent;
}

async function record(
  root: HTMLElement,
  does: string,
  key: string,
  mods: KeyboardEventInit = {},
): Promise<void> {
  rowOf(root, does).querySelector<HTMLButtonElement>(".key-button")?.click();
  await settle();
  press(key, mods);
  await settle();
}

test("a row records new keys, which work at once in place of the old ones", async () => {
  const { root, saves } = await start();

  await record(root, "Settings", "K", CTRL_SHIFT);

  expect(saves).toEqual([{ settings: ["Ctrl+Shift+K"] }]);
  expect(keysIn(root, "Settings")).toEqual(["Ctrl+Shift+K"]);
  press("Escape");
  await settle();
  expect(root.querySelector(".sheet")).toBeNull();
  press(",", { ctrlKey: true });
  await settle();
  expect(root.querySelector("main h1")?.textContent).toBe("Cerberus");
  press("K", CTRL_SHIFT);
  await settle();
  expect(root.querySelector("main h1")?.textContent).toBe("Settings");
});

test("the start page, hover texts and the gear's menu name the new keys", async () => {
  const { root } = await start({
    findChat: ["F7"],
    newTab: ["F8"],
    settings: ["F9"],
    shortcuts: [""],
  });
  press("Escape");
  await settle();

  expect(root.querySelector(".home-keys")?.textContent).toContain("F8");
  expect(button(root, "Search tabs and chats").title).toBe(
    "Search tabs and chats (F7)",
  );
  click(root, "Settings menu");
  expect(
    [...root.querySelectorAll("[role=menuitem]")].map((i) => i.textContent),
  ).toEqual(["SettingsF9", "Check for updates", "Keyboard shortcuts"]);
});

test("while a row waits, keys do nothing else, and Escape only ends the wait", async () => {
  const { root, saves } = await start();
  const slot = rowOf(root, "New tab").querySelector<HTMLButtonElement>(
    ".key-button",
  );
  slot?.click();
  await settle();
  expect(slot?.textContent).toBe("Press keys…");
  expect(slot?.getAttribute("aria-label")).toContain("Press the new keys");
  expect(root.querySelector("[role=status].sheet-said")?.textContent).toContain(
    "Escape cancels",
  );

  // The sheet's own keys would close it.
  press("?", SHEET);
  await settle();
  expect(root.querySelector(".sheet")).not.toBeNull();
  expect(noteIn(root)).toContain("taken by Keyboard shortcuts");
  click(root, "Cancel");
  slot?.click();
  await settle();
  press("Escape");
  await settle();

  expect(root.querySelector(".sheet")).not.toBeNull();
  expect(slot?.textContent).toBe("Ctrl+Shift+T");
  expect(document.activeElement).toBe(slot);
  expect(saves).toEqual([]);
});

test("a press never reaches what listens after the sheet", async () => {
  const { root } = await start();
  const seen: string[] = [];
  const listen = (event: KeyboardEvent) => seen.push(event.key);
  window.addEventListener("keydown", listen);
  rowOf(root, "Right panel")
    .querySelector<HTMLButtonElement>(".key-button")
    ?.click();
  await settle();

  press("a");
  press("r", { ctrlKey: true });
  press("Tab");
  window.removeEventListener("keydown", listen);

  expect(seen).toEqual([]);
});

test("the button takes the focus itself, and the Enter still held from opening it is ignored", async () => {
  const { root } = await start();
  const slot = rowOf(root, "New tab").querySelector<HTMLButtonElement>(
    ".key-button",
  );
  slot?.click();
  await settle();
  expect(document.activeElement).toBe(slot);

  press("Enter", { repeat: true });
  await settle();

  expect(noteIn(root)).toBe(
    "Escape cancels, Backspace leaves it without keys.",
  );
});

test("the focus leaving ends the wait, so typing elsewhere is typing again", async () => {
  const { root, saves } = await start();
  const slot = rowOf(root, "New tab").querySelector<HTMLButtonElement>(
    ".key-button",
  );
  slot?.click();
  await settle();

  slot?.dispatchEvent(new FocusEvent("blur"));
  await settle();
  press("K", CTRL_SHIFT);
  await settle();

  expect(slot?.textContent).toBe("Ctrl+Shift+T");
  expect(saves).toEqual([]);
});

test("a refusal says why and keeps waiting", async () => {
  const { root, saves } = await start();

  await record(root, "New tab", "c", { ctrlKey: true });
  expect(noteIn(root)).toBe("Claude Code and shells need Ctrl+C.");
  press("K", CTRL_SHIFT);
  await settle();

  expect(saves).toEqual([{ newTab: ["Ctrl+Shift+K"] }]);
  expect(noteIn(root)).toBeUndefined();
});

test("a plain Ctrl letter is taken with a note", async () => {
  const { root, saves } = await start();

  await record(root, "New tab", "k", { ctrlKey: true });

  expect(saves).toEqual([{ newTab: ["Ctrl+K"] }]);
  expect(noteIn(root)).toBe("The terminal won't get this key any more.");
});

test.each(["Backspace", "Delete"])(
  "%s leaves the action without keys",
  async (key) => {
    const { root, saves } = await start();

    await record(root, "Close tab", key);

    expect(saves).toEqual([{ closeTab: [""] }]);
    expect(keysIn(root, "Close tab")).toEqual(["No keys"]);
  },
);

test("a clash names the other action, and nothing changes until Use here instead", async () => {
  const { root, saves } = await start();

  await record(root, "New tab", "W", CTRL_SHIFT);
  expect(noteIn(root)).toContain("Ctrl+Shift+W is taken by Close tab.");
  expect(document.activeElement).toBe(button(root, "Use here instead"));
  press("Escape");
  await settle();
  expect(root.querySelector(".sheet")).not.toBeNull();
  expect(noteIn(root)).toBeUndefined();
  expect(saves).toEqual([]);

  await record(root, "New tab", "W", CTRL_SHIFT);
  click(root, "Use here instead");
  await settle();

  expect(saves).toEqual([{ newTab: ["Ctrl+Shift+W"], closeTab: [""] }]);
  expect(keysIn(root, "New tab")).toEqual(["Ctrl+Shift+W"]);
  expect(keysIn(root, "Close tab")).toEqual(["No keys"]);
});

test("Reset puts one action back, and asks when its keys are in use", async () => {
  const { root, saves } = await start({
    newTab: ["Ctrl+Shift+W"],
    closeTab: [""],
  });
  expect(root.querySelector("[aria-label='Reset Settings']")).toBeNull();

  click(root, "Reset Close tab");
  await settle();
  expect(noteIn(root)).toContain("Ctrl+Shift+W is taken by New tab.");
  expect(saves).toEqual([]);
  click(root, "Use here instead");
  await settle();
  expect(saves).toEqual([{ newTab: [""] }]);

  click(root, "Reset New tab");
  await settle();
  expect(saves.at(-1)).toEqual({});
  expect(keysIn(root, "New tab")).toEqual(["Ctrl+Shift+T"]);
});

test("Reset all asks once, and shows only with something changed", async () => {
  const { root, saves } = await start({ newTab: ["F8"], panel: [""] });

  click(root, "Reset all");
  await settle();
  expect(saves).toEqual([]);
  expect(document.activeElement).toBe(button(root, "Cancel"));
  click(root, "Reset all");
  await settle();

  expect(saves).toEqual([{}]);
  expect(keysIn(root, "New tab")).toEqual(["Ctrl+Shift+T"]);
  expect(() => button(root, "Reset all")).toThrow();
  expect(root.querySelector(".sheet")).not.toBeNull();
});

test("a failed save says so and keeps the old keys", async () => {
  const { root, failing } = await start();
  failing.on = true;

  await record(root, "New tab", "K", CTRL_SHIFT);

  expect(noteIn(root)).toContain("Not saved");
  expect(keysIn(root, "New tab")).toEqual(["Ctrl+Shift+T"]);
});

test("rename, moving rows and a new line have no button", async () => {
  const { root } = await start();
  for (const does of [
    "Rename the focused tab or project",
    "Move the focused tab, project or card",
    "New line in a message",
  ]) {
    expect(rowOf(root, does).querySelector("button")).toBeNull();
    expect(rowOf(root, does).querySelector("kbd.fixed")).not.toBeNull();
  }
});

/** Holds every save until told to let them through. */
function heldSaves() {
  let release = () => {};
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  return { saved: () => gate, release };
}

test("a clash with a change still being saved is asked about, not saved twice", async () => {
  const { saved, release } = heldSaves();
  const { root, saves } = await start(undefined, saved);

  await record(root, "New tab", "F8");
  await record(root, "Right panel", "F8");
  release();
  await settle();
  await settle();

  expect(saves).toEqual([{ newTab: ["F8"] }]);
  expect(noteIn(root)).toContain("F8 is taken by New tab.");
});

test("two edits waiting for one save are looked at in turn", async () => {
  const { saved, release } = heldSaves();
  const { root, saves } = await start(undefined, saved);

  await record(root, "New tab", "F9");
  await record(root, "Right panel", "F8");
  await record(root, "Settings", "F8");
  release();
  await settle();
  await settle();

  expect(saves).toEqual([
    { newTab: ["F9"] },
    { newTab: ["F9"], panel: ["F8"] },
  ]);
  expect(noteIn(root)).toContain("F8 is taken by Right panel.");
});

test("a Reset all that lands late leaves a row waiting", async () => {
  const { saved, release } = heldSaves();
  const { root } = await start({ newTab: ["F8"] }, saved);
  click(root, "Reset all");
  await settle();
  click(root, "Reset all");
  const slot = rowOf(root, "Right panel").querySelector<HTMLButtonElement>(
    ".key-button",
  );
  slot?.click();
  await settle();

  release();
  await settle();
  await settle();

  expect(slot?.textContent).toBe("Press keys…");
  expect(document.activeElement).toBe(slot);
});

test("the gear menu keeps its focused item when a save lands", async () => {
  const { saved, release } = heldSaves();
  const { root } = await start(undefined, saved);
  await record(root, "Settings", "F8");
  press("Escape");
  await settle();
  click(root, "Settings menu");
  await settle();
  const item = root.querySelector("[role=menuitem]");
  expect(document.activeElement).toBe(item);

  release();
  await settle();
  await settle();

  expect(item?.textContent).toBe("SettingsF8");
  expect(document.activeElement).toBe(item);
});

test("Settings opens the sheet", async () => {
  const { root } = await start();
  press("Escape");
  await settle();
  openSettings(root);
  await settle();

  click(root, "See and change shortcuts…");
  await settle();

  expect(root.querySelector(".sheet")).not.toBeNull();
});

test("a key Cerberus takes never reaches a terminal, even under a dialog, and a freed one does", async () => {
  const { root } = await start({ newTab: ["Ctrl+K"] });
  const pane = document.createElement("div");
  pane.className = "xterm";
  const input = document.createElement("textarea");
  pane.append(input);
  root.append(pane);
  const got: string[] = [];
  input.addEventListener("keydown", (event) => got.push(event.key));
  const type = (key: string, mods: KeyboardEventInit) =>
    input.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, ...mods }),
    );

  type("k", { ctrlKey: true });
  press("Escape");
  await settle();
  type("T", CTRL_SHIFT);

  expect(got).toEqual(["T"]);
});

test("two quick changes both stay", async () => {
  let core: Profiles = SAVED;
  mockIPC(async (_cmd, args) => {
    const shortcuts = field(args, "shortcuts") as SavedShortcuts;
    await settle();
    core = { ...core, shortcuts, revision: core.revision + 1 };
    return core;
  });
  await createRoot(async (dispose) => {
    const [profiles, setProfiles] = createSignal<Profiles>(SAVED);
    const keys = createShortcutKeys({ profiles, changed: setProfiles });
    const set = (shortcut: Shortcut, to: string) =>
      keys.change((now) => rebind(now, { shortcut, slot: 0 }, to));
    await Promise.all([set("newTab", "F8"), set("panel", "F9")]);
    dispose();
  });

  expect(core.shortcuts).toEqual({ newTab: ["F8"], panel: ["F9"] });
});

test("on macOS the menu follows each change and lets go of its keys while a row waits", async () => {
  const sent: unknown[] = [];
  mockIPC((cmd, args) => {
    if (cmd === "set_menu_keys") sent.push(args);
    return null;
  });
  await createRoot(async (dispose) => {
    const [profiles, setProfiles] = createSignal<Profiles>(SAVED);
    const keys = createShortcutKeys({ profiles, changed: setProfiles }, "mac");
    await settle();
    keys.setWaiting(true);
    keys.setWaiting(false);
    setProfiles({ ...SAVED, shortcuts: { settings: ["Cmd+J"] } });
    await settle();
    dispose();
  });

  expect(sent).toEqual([
    { settings: "Cmd+,", shortcuts: "Cmd+/", quit: "Cmd+Q" },
    { settings: null, shortcuts: null, quit: null },
    { settings: "Cmd+,", shortcuts: "Cmd+/", quit: "Cmd+Q" },
    { settings: "Cmd+J", shortcuts: "Cmd+/", quit: "Cmd+Q" },
  ]);
});
