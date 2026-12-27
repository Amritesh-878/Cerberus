import { afterEach, beforeEach, expect, test } from "vitest";

import {
  cleanup,
  emit,
  open,
  openSettings,
  ptyCore,
  renderApp,
  row,
  SAVED,
  settle,
} from "./harness";
import screens from "./index.css?raw";
import type { Segment } from "./live";
import type { SavedTab } from "./saved";
import shared from "./ui/ui.css?raw";

let sheet: HTMLStyleElement;

beforeEach(() => {
  sheet = document.createElement("style");
  // The import is inlined by the build, which these tests go without.
  sheet.textContent = shared + screens.replace(/^@import.*$/m, "");
  document.head.append(sheet);
});

afterEach(async () => {
  sheet.remove();
  await cleanup();
});

const NOW = Date.now();

function segment(account: number, used: number): Segment {
  return {
    account,
    used,
    resetsAt: Math.floor(NOW / 1000) + 7_200,
    asOf: null,
    lastReading: NOW,
    silent: false,
  };
}

function tab(id: number, title: string, parentId: number | null): SavedTab {
  return {
    id,
    projectId: 1,
    parentId,
    title,
    program: "claude",
    cwd: null,
    account: 0,
  };
}

function appWith(accounts: number) {
  const pty = ptyCore();
  const profiles = {
    ...SAVED,
    accounts: SAVED.accounts.slice(0, accounts),
    defaultAccount: 0,
    panel: { ...SAVED.panel, open: true },
  };
  const pool = {
    fiveHour: profiles.accounts.map((a) => segment(a.id, 42)),
    sevenDay: profiles.accounts.map((a) => segment(a.id, 18)),
  };
  const root = renderApp(() => profiles, {
    ...pty.core,
    live_view: () => ({
      tabs: [],
      meters: [],
      pool,
      warnings: [],
      agy: { fiveHour: [], sevenDay: [] },
      agyWarning: null,
    }),
    update_about: () => ({ version: "1.0.0", packageManaged: false }),
    tree_load: () => ({
      tree: {
        projects: [{ id: 1, name: "alpha", folder: String.raw`C:\alpha` }],
        tabs: [tab(2, "planner", null), tab(3, "coder", 2)],
        nextId: 4,
      },
      notice: null,
      ended: [],
    }),
  });
  return { root, spawned: pty.spawned };
}

function px(value: string): number {
  return Number.parseFloat(value) || 0;
}

/** The text of each cell under the column its style puts it in; a cell the grid would place by its order has none. */
function byColumn(line: Element): Map<string, string> {
  return new Map(
    [...line.children].map((cell) => [
      getComputedStyle(cell).gridColumnStart,
      cell.textContent,
    ]),
  );
}

test.each([1, 2])(
  "with %i account(s), each percent sits under its own heading",
  async (accounts) => {
    const root = await appWith(accounts).root;
    await open(root, "planner");

    const [head, ...lines] = [...root.querySelectorAll(".usage-row")];
    if (!head) throw new Error("no usage rows");
    const column = (heading: string) =>
      [...byColumn(head)].find(([, text]) => text === heading)?.[0] ?? "";

    expect(column("5-hour")).toMatch(/^\d+$/);
    expect(lines).toHaveLength(accounts);
    for (const line of lines) {
      const cells = byColumn(line);
      expect(cells.get(column("5-hour"))).toBe("42%");
      expect(cells.get(column("Weekly"))).toBe("18%");
      expect(cells.get(column("Resets"))).toMatch(/\d/);
    }
  },
);

test("the hover box of What's new in this version leaves room around its text", async () => {
  const root = await appWith(1).root;
  openSettings(root);
  await settle();

  const toggle = [...root.querySelectorAll("button")].find((b) =>
    b.textContent.startsWith("What's new"),
  );
  if (!toggle) throw new Error("no notes button");
  const style = getComputedStyle(toggle);

  expect(px(style.paddingLeft)).toBeGreaterThanOrEqual(6);
  expect(px(style.paddingRight)).toBeGreaterThanOrEqual(6);
  // The text still starts where the lines above and below it do.
  expect(px(style.marginLeft)).toBe(-px(style.paddingLeft));
});

test("a tab's mark sits where its close button's X does", async () => {
  const { root: rendering, spawned } = appWith(1);
  const root = await rendering;
  await open(root, "planner");
  await open(root, "coder");
  emit(spawned, 0, { state: "working" });
  emit(spawned, 1, { state: "working" });
  await settle();

  const centre = (mark: Element | null, select: Element | null) => {
    if (!mark || !select) throw new Error("no mark");
    const style = getComputedStyle(mark);
    return (
      px(getComputedStyle(select).paddingRight) +
      px(style.marginRight) +
      px(style.width) / 2
    );
  };
  for (const title of ["planner", "coder"]) {
    const line = row(root, title);
    const close = line.querySelector(".close");
    if (!close) throw new Error("no close button");
    const style = getComputedStyle(close);

    expect(
      centre(line.querySelector(".mark"), line.querySelector(".tab-select")),
    ).toBe(px(style.right) + px(style.width) / 2);
  }

  emit(spawned, 0, { state: "idle" });
  await settle();
  const waiting = row(root, "planner");
  expect(waiting.querySelector(".mark.waiting")).not.toBeNull();
  expect(
    centre(
      waiting.querySelector(".mark"),
      waiting.querySelector(".tab-select"),
    ),
  ).toBe(17);
});
