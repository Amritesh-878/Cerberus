import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test, vi } from "vitest";

import type { Profiles } from "./accounts";
import {
  button,
  cleanup,
  click,
  EMPTY,
  press,
  renderApp,
  SAVED,
  settle,
} from "./harness";

afterEach(async () => {
  await cleanup();
  vi.restoreAllMocks();
});

const AVAILABLE = { kind: "available", version: "9.9.9", notes: "" };

type Answer = (args: unknown) => unknown;

async function start(
  answers: Record<string, Answer> = {},
  profiles: Profiles = SAVED,
) {
  const checks: unknown[] = [];
  const scrolled = vi
    .spyOn(Element.prototype, "scrollIntoView")
    .mockImplementation(() => undefined);
  const root = await renderApp(() => profiles, {
    update_about: () => ({ version: "1.1.8", packageManaged: false }),
    update_check: (args) => {
      checks.push(args);
      return { kind: "upToDate" };
    },
    ...answers,
  });
  return { root, checks, scrolled };
}

function shownPage(root: HTMLElement): string | undefined {
  return root.querySelector("main h1")?.textContent;
}

function items(root: HTMLElement): HTMLElement[] {
  return [
    ...root.querySelectorAll<HTMLElement>(
      "[aria-label='Settings menu'][role=menu] [role=menuitem]",
    ),
  ];
}

async function pick(root: HTMLElement, label: string): Promise<void> {
  click(root, "Settings menu");
  const item = items(root).find((i) => i.textContent.startsWith(label));
  if (!item) throw new Error(`no ${label} item`);
  item.click();
  await settle();
}

const WAYS = [
  {
    way: "the macOS menu",
    settings: () => emitEvent("show-settings"),
    updates: () => emitEvent("check-updates"),
  },
  {
    way: "the gear's menu",
    settings: (root: HTMLElement) => pick(root, "Settings"),
    updates: (root: HTMLElement) => pick(root, "Check for updates"),
  },
];

test.each(WAYS)(
  "Settings in $way shows Accounts and checks nothing",
  async ({ settings }) => {
    const { root, checks } = await start();

    await settings(root);
    await settle();

    expect(shownPage(root)).toBe("Accounts");
    expect(checks).toHaveLength(0);
  },
);

test.each(WAYS)(
  "Check for updates in $way shows About and checks once, and leaves the check on start off",
  async ({ updates }) => {
    const set = vi.fn();
    const { root, checks, scrolled } = await start({ set_check_updates: set });

    await updates(root);
    await settle();

    const about = root.querySelector(".update-setting");
    expect(shownPage(root)).toBe("Accounts");
    expect(checks).toHaveLength(1);
    expect(about?.textContent).toContain("Cerberus is up to date");
    expect(scrolled.mock.contexts).toContain(about);
    expect(set).not.toHaveBeenCalled();
  },
);

test("a second ask while the first check runs only shows the screen", async () => {
  const check = vi.fn(() => new Promise(() => undefined));
  const { root } = await start({ update_check: check });

  await emitEvent("check-updates");
  await settle();
  click(root, "Done");
  await settle();
  await emitEvent("check-updates");
  await settle();

  expect(shownPage(root)).toBe("Accounts");
  expect(check).toHaveBeenCalledTimes(1);
});

test("with a version already offered it stays offered", async () => {
  const check = vi.fn(() => AVAILABLE);
  const { root } = await start({ update_check: check });

  await emitEvent("check-updates");
  await settle();
  await emitEvent("check-updates");
  await settle();

  expect(check).toHaveBeenCalledTimes(1);
  expect(button(root, "Update to 9.9.9…")).toBeDefined();
});

test("an install its package manager updates never checks", async () => {
  const { root, checks } = await start({
    update_about: () => ({ version: "1.1.8", packageManaged: true }),
  });

  await pick(root, "Check for updates");

  expect(checks).toHaveLength(0);
  expect(root.querySelector(".update-setting")?.textContent).toContain(
    "Update it there.",
  );
});

test("opening Accounts later does not scroll to About again", async () => {
  const { root, scrolled } = await start();
  await emitEvent("check-updates");
  await settle();
  click(root, "Done");
  await settle();
  scrolled.mockClear();

  await emitEvent("show-settings");
  await settle();

  expect(scrolled).not.toHaveBeenCalled();
});

test.each(["show-settings", "check-updates"])(
  "%s does nothing during first setup",
  async (event) => {
    const { root, checks } = await start({}, EMPTY);
    const before = shownPage(root);

    await emitEvent(event);
    await settle();

    expect(shownPage(root)).toBe(before);
    expect(root.querySelector(".steps")).not.toBeNull();
    expect(checks).toHaveLength(0);
  },
);

test.each(["show-settings", "check-updates"])(
  "%s leaves an open dialog as it is",
  async (event) => {
    const { root, checks } = await start();
    press("?", { code: "Slash", ctrlKey: true, shiftKey: true });
    await settle();
    expect(root.querySelector(".sheet")).not.toBeNull();

    await emitEvent(event);
    await settle();

    expect(root.querySelector(".sheet")).not.toBeNull();
    expect(shownPage(root)).toBe("Cerberus");
    expect(checks).toHaveLength(0);
  },
);

test("a dialog the window does not track itself holds them back too", async () => {
  const { root } = await start();
  const dialog = document.createElement("div");
  dialog.setAttribute("aria-modal", "true");
  document.body.append(dialog);

  await emitEvent("show-settings");
  await settle();

  expect(shownPage(root)).toBe("Cerberus");
});

test("Ctrl+comma opens Accounts, but not over a dialog or in setup", async () => {
  const { root } = await start();
  press("?", { code: "Slash", ctrlKey: true, shiftKey: true });
  await settle();
  press(",", { ctrlKey: true });
  await settle();
  expect(shownPage(root)).toBe("Cerberus");
  press("Escape");
  await settle();

  press(",", { ctrlKey: true });
  await settle();

  expect(shownPage(root)).toBe("Accounts");
});

test("the gear's menu works by keyboard and gives the focus back", async () => {
  const { root } = await start();
  const gear = button(root, "Settings menu");
  const key = (name: string) =>
    document.activeElement?.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, bubbles: true }),
    );
  gear.click();
  await settle();

  expect(gear.getAttribute("aria-expanded")).toBe("true");
  expect(items(root).map((i) => i.textContent)).toEqual([
    "SettingsCtrl+,",
    "Check for updates",
    "Keyboard shortcutsCtrl+Shift+/",
  ]);
  expect(document.activeElement).toBe(items(root)[0]);
  key("ArrowDown");
  expect(document.activeElement).toBe(items(root)[1]);
  key("ArrowUp");
  key("ArrowUp");
  expect(document.activeElement).toBe(items(root)[2]);

  key("Escape");
  await settle();
  expect(items(root)).toHaveLength(0);
  expect(document.activeElement).toBe(gear);

  gear.click();
  await settle();
  key("Tab");
  await settle();
  expect(items(root)).toHaveLength(0);
  expect(document.activeElement).toBe(gear);

  await pick(root, "Keyboard shortcuts");
  expect(root.querySelector(".sheet")?.textContent).toContain("Ctrl+,");
});
