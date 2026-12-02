import type { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import {
  cleanup,
  click,
  field,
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
const observers: (() => void)[] = [];
class FakeResizeObserver {
  constructor(private readonly changed: () => void) {}
  observe() {
    observers.push(this.changed);
  }
  unobserve() {}
  disconnect() {
    observers.splice(observers.indexOf(this.changed), 1);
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
