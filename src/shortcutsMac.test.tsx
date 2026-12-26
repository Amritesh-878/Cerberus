import { afterEach, expect, test, vi } from "vitest";

import {
  cleanup,
  click,
  field,
  press,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import type { SavedShortcuts } from "./keys";

// Read once as the modules load, so it is set before any of them.
vi.hoisted(() => {
  Object.defineProperty(navigator, "userAgent", {
    value: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1",
  });
});

afterEach(cleanup);

test("an action with two sets of keys shows both and changes each", async () => {
  const saves: unknown[] = [];
  let now = SAVED;
  const root = await renderApp(() => now, {
    set_shortcuts: (args) => {
      const shortcuts = field(args, "shortcuts") as SavedShortcuts;
      saves.push(shortcuts);
      now = { ...now, shortcuts, revision: now.revision + 1 };
      return now;
    },
  });
  press("/", { metaKey: true });
  await settle();
  const buttons = () => [
    ...root.querySelectorAll<HTMLButtonElement>(
      ".key-button[aria-label^='Next tab']",
    ),
  ];
  const texts = () => buttons().map((b) => b.textContent);
  expect(texts()).toEqual(["Cmd+Shift+]", "Ctrl+Tab"]);

  buttons()[1]?.click();
  press("}", { code: "BracketRight", metaKey: true, shiftKey: true });
  await settle();
  expect(root.querySelector(".key-note")?.textContent).toBe(
    "Next tab has Cmd+Shift+] already.",
  );
  press("∆", { code: "KeyJ", metaKey: true, altKey: true });
  await settle();
  expect(texts()).toEqual(["Cmd+Shift+]", "Cmd+Option+J"]);
  expect(saves).toEqual([{ nextTab: [null, "Cmd+Option+J"] }]);

  click(root, "Reset Next tab");
  await settle();
  expect(texts()).toEqual(["Cmd+Shift+]", "Ctrl+Tab"]);
  expect(saves.at(-1)).toEqual({});
});
