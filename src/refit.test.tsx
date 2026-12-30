import type { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import {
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

// happy-dom lays nothing out, so the pane's size is this, as the fit addon would measure it.
const pane = vi.hoisted(() => ({ cols: 100, rows: 30 }));

vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    term: Terminal | undefined;
    activate(term: Terminal) {
      this.term = term;
    }
    dispose() {
      this.term = undefined;
    }
    fit() {
      const term = this.term;
      if (term && (term.cols !== pane.cols || term.rows !== pane.rows))
        term.resize(pane.cols, pane.rows);
    }
  },
}));

// Fired by hand, as a browser fires it when an observed element changes size.
let observers: (() => void)[] = [];
let watched: { target: Element; changed: () => void }[] = [];
class FakeResizeObserver {
  constructor(private readonly changed: () => void) {
    observers.push(changed);
  }
  observe(target: Element) {
    watched.push({ target, changed: this.changed });
  }
  unobserve() {}
  disconnect() {
    observers = observers.filter((changed) => changed !== this.changed);
    watched = watched.filter(({ changed }) => changed !== this.changed);
  }
}

const realObserver = globalThis.ResizeObserver;
beforeEach(() => {
  globalThis.ResizeObserver =
    FakeResizeObserver as unknown as typeof ResizeObserver;
});
afterEach(async () => {
  await cleanup();
  globalThis.ResizeObserver = realObserver;
  Object.assign(pane, { cols: 100, rows: 30 });
});

test("folding the sidebar refits the terminal and resizes its program", async () => {
  const pty = ptyCore();
  const resized: unknown[] = [];
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    pty_resize: (args: unknown) => {
      resized.push(args);
    },
    set_sidebar_collapsed: (args: unknown) => ({
      ...SAVED,
      sidebarCollapsed: field(args, "collapsed") as boolean,
      revision: 1,
    }),
  });
  click(root, "New project");
  await settle();
  const box = root.querySelector(".new-tab");
  if (!box) throw new Error("no new tab box");
  click(box, "Claude Code");
  await settle();
  expect(pty.spawned).toHaveLength(1);
  const request = field(pty.spawned[0], "request");

  press("E", { ctrlKey: true, shiftKey: true });
  await settle();
  Object.assign(pane, { cols: 132, rows: 41 });
  observers.forEach((changed) => {
    changed();
  });
  // The program hears of a size only once it has held still, after the fit and settle timers.
  await vi.waitFor(
    () => {
      expect(resized).toHaveLength(1);
    },
    { timeout: 2000 },
  );

  expect([field(request, "cols"), field(request, "rows")]).toEqual([100, 30]);
  expect(root.querySelector("nav.rail")).not.toBeNull();
  expect(resized).toHaveLength(1);
  expect(resized[0]).toMatchObject({ id: 1, cols: 132, rows: 41 });
});

/** Two shells, the second one shown. */
async function twoShells() {
  const pty = ptyCore();
  const resized: unknown[] = [];
  const shells = (title: string, id: number) => ({
    id,
    projectId: 1,
    parentId: null,
    title,
    program: "powershell",
    cwd: String.raw`C:\code\p1`,
    account: 1,
  });
  const root = await renderApp(() => SAVED, {
    ...pty.core,
    pty_resize: (args: unknown) => {
      resized.push(args);
    },
    tree_load: () => ({
      tree: {
        projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\p1` }],
        tabs: [shells("one", 2), shells("two", 3)],
        nextId: 4,
      },
      notice: null,
    }),
    tree_save: () => null,
  });
  await open(root, "one");
  await open(root, "two");
  expect(pty.spawned).toHaveLength(2);
  return { root, resized };
}

test("a hidden tab refits once when shown, not on every resize while hidden", async () => {
  const { root, resized } = await twoShells();

  for (const cols of [110, 120, 130]) {
    Object.assign(pane, { cols, rows: 30 });
    observers.forEach((changed) => {
      changed();
    });
    await new Promise((resolve) => setTimeout(resolve, 60));
  }
  await vi.waitFor(
    () => {
      expect(resized.some((r) => field(r, "id") === 2)).toBe(true);
    },
    { timeout: 2000 },
  );
  expect(resized.filter((r) => field(r, "id") === 1)).toEqual([]);

  await open(root, "one");
  await vi.waitFor(
    () => {
      expect(resized.filter((r) => field(r, "id") === 1)).toHaveLength(1);
    },
    { timeout: 2000 },
  );
  expect(resized.find((r) => field(r, "id") === 1)).toMatchObject({
    cols: 130,
    rows: 30,
  });
});

test("a hidden tab's new size is seen though a browser reports none of what is in it", async () => {
  const { root, resized } = await twoShells();
  Object.assign(pane, { cols: 90, rows: 24 });
  watched
    .filter(
      ({ target }) => !target.parentElement?.closest(".tab-view:not(.shown)"),
    )
    .forEach(({ changed }) => {
      changed();
    });
  await vi.waitFor(
    () => {
      expect(resized).toHaveLength(1);
    },
    { timeout: 2000 },
  );
  expect(resized[0]).toMatchObject({ id: 2, cols: 90, rows: 24 });

  await open(root, "one");
  await vi.waitFor(
    () => {
      expect(resized).toHaveLength(2);
    },
    { timeout: 2000 },
  );
  expect(resized[1]).toMatchObject({ id: 1, cols: 90, rows: 24 });
});
