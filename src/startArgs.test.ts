import { createRoot } from "solid-js";
import { expect, test } from "vitest";

import type { SpawnSpec } from "./pty";
import { createStartArgs } from "./startArgs";

const AGY: SpawnSpec = {
  program: String.raw`C:\npm\agy.cmd`,
  args: ["--flag"],
  cwd: String.raw`C:\code\p1`,
  account: null,
};

test("the arguments asked for a start apply to that start only", () => {
  createRoot((dispose) => {
    const starts = createStartArgs();
    starts.ask(2, 3, ["--continue"]);
    starts.ran(2, 3);

    expect(starts.specFor(2, AGY, 3).args).toEqual(["--flag", "--continue"]);
    expect(starts.specFor(5, AGY, 3).args).toEqual(["--flag"]);
    dispose();
  });
});

test("any other start of the tab drops them, even one that comes back to the same number", () => {
  createRoot((dispose) => {
    const starts = createStartArgs();
    starts.ask(2, 3, ["--continue"]);
    starts.ran(2, 3);

    // Edit environment stops the tab, then starts it one higher; a reset could land on 3 again.
    starts.ran(2, 0);
    expect(starts.specFor(2, AGY, 3).args).toEqual(["--flag"]);
    starts.ran(2, 4);
    expect(starts.specFor(2, AGY, 4)).toBe(AGY);
    dispose();
  });
});
