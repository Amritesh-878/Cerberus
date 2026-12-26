import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, test } from "vitest";

import { EMPTY } from "./harness";
import { NewTab } from "./NewTab";
import type { ProgramChoice } from "./pty";

const DEMO = { id: 1, name: "demo", folder: "/home/u/demo" };

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  document.body.innerHTML = "";
});

function programs(): ProgramChoice[] {
  const base = {
    args: [],
    imagePasteKey: null,
    installCommand: null,
    installShell: null,
    searched: null,
  };
  return [
    {
      ...base,
      id: "claude",
      label: "Claude Code",
      program: null,
      isShell: false,
    },
    {
      ...base,
      id: "fish",
      label: "fish",
      program: "/usr/bin/fish",
      isShell: true,
    },
    {
      ...base,
      id: "agy",
      label: "Antigravity CLI",
      program: "/usr/bin/agy",
      isShell: false,
    },
  ];
}

function show(first: ProgramChoice[] | undefined) {
  const [listed, setListed] = createSignal(first);
  const root = document.createElement("div");
  document.body.append(root);
  dispose = render(
    () => (
      <NewTab
        project={DEMO}
        projects={[DEMO]}
        planners={() => []}
        profiles={EMPTY}
        programs={listed()}
        programsError={undefined}
        statuses={{ get: () => undefined, refresh: () => undefined }}
        anchor={undefined}
        side="beside"
        onLaunch={() => undefined}
        onDismiss={() => undefined}
      />
    ),
    root,
  );
  return { root, setListed };
}

test("listing the programs again keeps focus on the same row", () => {
  const { setListed } = show(programs());
  const focused = document.activeElement;
  expect(focused?.textContent).toContain("Antigravity CLI");

  setListed(programs());

  expect(document.activeElement).toBe(focused);
  expect(document.activeElement?.textContent).toContain("Antigravity CLI");
});

test("a box opened before the programs load focuses the first once they do", () => {
  const { root, setListed } = show(undefined);
  expect(root.textContent).toContain("Looking for programs");

  setListed(programs());

  expect(root.textContent).not.toContain("Looking for programs");
  expect(document.activeElement?.textContent).toContain("Antigravity CLI");
});

test("with one project the box names it and offers no list", () => {
  const { root } = show(programs());

  expect(root.querySelector(".menu-title strong")?.textContent).toBe("demo");
  expect(root.querySelector("select")).toBeNull();
});
