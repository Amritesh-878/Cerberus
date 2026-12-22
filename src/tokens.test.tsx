import { afterEach, expect, test } from "vitest";

import type { PanelPrefs, Profiles } from "./accounts";
import {
  cleanup,
  field,
  open,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import { readingTime } from "./live";
import type { SavedTree } from "./saved";
import {
  type AccountTokens,
  cacheText,
  costText,
  countText,
  type ModelRow,
  rowsCostText,
  tokensText,
  totalCost,
} from "./tokens";

afterEach(cleanup);

const TREE: SavedTree = {
  projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\alpha` }],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: null,
      account: 1,
    },
  ],
  nextId: 4,
};

const OPEN_PANEL: Profiles = {
  ...SAVED,
  panel: { ...SAVED.panel, open: true },
};

function model(name: string, input: number, cost: number | null): ModelRow {
  return {
    model: name,
    tokens: {
      input,
      output: 34_000,
      cacheRead: 8_100_000,
      cacheWrite: 450_000,
    },
    cost,
  };
}

const COUNTS: AccountTokens[] = [
  {
    account: 1,
    today: [
      model("Opus 5.5", 1_200_000, 3.1),
      model("claude-opus-4-5", 5, null),
    ],
    week: [model("Opus 5.5", 9_000_000, 22.4)],
    month: [model("Opus 5.5", 30_000_000, 80)],
  },
  {
    account: 0,
    today: [],
    week: [model("claude-opus-4-5", 7, null)],
    month: [model("Haiku 5.5", 900, 0.004)],
  },
];

function tokensCard(root: HTMLElement): HTMLElement {
  const found = root.querySelector<HTMLElement>(".token-usage");
  if (!found) throw new Error("no tokens section");
  return found;
}

test("tokens and their numbers read plainly", () => {
  expect(countText(950)).toBe("950");
  expect(countText(34_400)).toBe("34K");
  expect(countText(1_200_000)).toBe("1.2M");
  expect(countText(3_000_000)).toBe("3M");
  expect(countText(999_600)).toBe("1M");
  expect(costText(3.104)).toBe("$3.10");
  expect(costText(0.004)).toBe("<$0.01");
  expect(costText(0)).toBe("$0.00");
  expect(costText(null)).toBe("no price");
  expect(tokensText(model("x", 1_200_000, null).tokens)).toBe(
    "in 1.2M · out 34K · cache 8.6M",
  );
  expect(cacheText(model("x", 1, null).tokens)).toBe(
    "cache read 8.1M · cache write 450K",
  );
  expect(totalCost([model("a", 1, 1.5), model("b", 1, null)])).toBe(1.5);
  expect(rowsCostText([model("a", 1, 1.5), model("b", 1, null)])).toBe("$1.50");
  expect(rowsCostText([model("a", 1, null), model("b", 1, null)])).toBe(
    "no price",
  );
});

test("the Usage card lists tokens per account and model for the picked range, priced or not", async () => {
  const pty = ptyCore();
  const asked: unknown[] = [];
  const saved: PanelPrefs[] = [];
  let profiles = OPEN_PANEL;
  const root = await renderApp(() => profiles, {
    ...pty.core,
    set_panel: (args: unknown) => {
      const panel = field(args, "panel") as PanelPrefs;
      saved.push(panel);
      profiles = { ...profiles, panel, revision: profiles.revision + 1 };
      return profiles;
    },
    tree_load: () => ({ tree: TREE, notice: null }),
    panel_changes: () => ({ kind: "notRepo" }),
    panel_prs: () => [],
    panel_connectors: () => ({ servers: [], unreadable: [] }),
    panel_skills: () => [],
    usage_tokens: (args: unknown) => {
      asked.push(field(args, "offsetMinutes"));
      return COUNTS;
    },
  });
  await open(root, "planner");
  await settle();

  const section = tokensCard(root);
  expect(asked[0]).toBe(-new Date().getTimezoneOffset());
  // Folded at first to one line: the range and every account's total.
  const fold = section.querySelector<HTMLButtonElement>(".token-fold");
  expect(fold?.getAttribute("aria-expanded")).toBe("false");
  expect(fold?.textContent).toBe("TokensToday $3.10");
  expect(section.querySelector(".token-account")).toBeNull();
  expect(section.querySelector(".token-ranges")).toBeNull();
  // The minute may turn between the count and this line.
  const now = Date.now();
  expect(
    [now, now - 60_000].map((at) => `counted ${readingTime(at)}`),
  ).toContain(fold?.title);
  fold?.click();
  await settle();
  expect(fold?.title).toBe("");
  expect(fold?.getAttribute("aria-expanded")).toBe("true");
  expect(saved.at(-1)?.expanded).toEqual(["tokens"]);
  const rows = () =>
    [...section.querySelectorAll(".token-row")].map((r) => r.textContent);
  const lines = () =>
    [...section.querySelectorAll(".token-detail")].map((l) => [
      l.textContent,
      l.getAttribute("title"),
    ]);
  // Two models today: a line for each, its cost, and its tokens with the cache split on hover.
  expect(rows()).toEqual(["Opus 5.5$3.10", "claude-opus-4-5no price"]);
  expect(lines()).toEqual([
    ["in 1.2M · out 34K · cache 8.6M", "cache read 8.1M · cache write 450K"],
    ["in 5 · out 34K · cache 8.6M", "cache read 8.1M · cache write 450K"],
  ]);
  expect(section.querySelector(".token-account-head")?.textContent).toBe(
    "work$3.10",
  );
  expect(
    section.textContent.match(/API price estimate, not your bill/g),
  ).toHaveLength(1);

  const month = [...section.querySelectorAll("button")].find(
    (b) => b.textContent === "30 days",
  );
  month?.click();
  await settle();
  expect(month?.getAttribute("aria-pressed")).toBe("true");
  // One model each: no model lines, the model named small after the account, and the cost once.
  expect(rows()).toEqual([]);
  expect(
    [...section.querySelectorAll(".token-account-head")].map(
      (h) => h.textContent,
    ),
  ).toEqual(["workOpus 5.5$80.00", "personalHaiku 5.5<$0.01"]);
  expect(lines().map(([text]) => text)).toEqual([
    "in 30M · out 34K · cache 8.6M",
    "in 900 · out 34K · cache 8.6M",
  ]);

  // A lone model with no price says so, rather than a $0.00 total.
  [...section.querySelectorAll("button")]
    .find((b) => b.textContent === "7 days")
    ?.click();
  await settle();
  expect(
    [...section.querySelectorAll(".token-account-head")].map(
      (h) => h.textContent,
    ),
  ).toEqual(["workOpus 5.5$22.40", "personalclaude-opus-4-5no price"]);
});

test("a range where no model has a price says no price, folded and open, and an empty range says no replies", async () => {
  const pty = ptyCore();
  let profiles = OPEN_PANEL;
  const unpriced: AccountTokens[] = [
    {
      account: 1,
      today: [model("claude-opus-4-5", 5, null), model("claude-x", 9, null)],
      week: [],
      month: [],
    },
  ];
  const root = await renderApp(() => profiles, {
    ...pty.core,
    set_panel: (args: unknown) => {
      const panel = field(args, "panel") as PanelPrefs;
      profiles = { ...profiles, panel, revision: profiles.revision + 1 };
      return profiles;
    },
    tree_load: () => ({ tree: TREE, notice: null }),
    panel_changes: () => ({ kind: "notRepo" }),
    panel_prs: () => [],
    panel_connectors: () => ({ servers: [], unreadable: [] }),
    panel_skills: () => [],
    usage_tokens: () => unpriced,
  });
  await open(root, "planner");
  await settle();

  const section = tokensCard(root);
  const fold = section.querySelector<HTMLButtonElement>(".token-fold");
  expect(fold?.textContent).toBe("TokensToday no price");
  fold?.click();
  await settle();
  expect(section.querySelector(".token-account-head")?.textContent).toBe(
    "workno price",
  );
  [...section.querySelectorAll("button")]
    .find((b) => b.textContent === "7 days")
    ?.click();
  fold?.click();
  await settle();
  expect(fold?.textContent).toBe("Tokens7 days no replies");
});

test("a first count that fails says why and doesn't claim to be counting", async () => {
  const pty = ptyCore();
  const root = await renderApp(() => OPEN_PANEL, {
    ...pty.core,
    tree_load: () => ({ tree: TREE, notice: null }),
    panel_changes: () => ({ kind: "notRepo" }),
    panel_prs: () => [],
    panel_connectors: () => ({ servers: [], unreadable: [] }),
    panel_skills: () => [],
    usage_tokens: () => {
      throw new Error("the accounts file is not valid");
    },
  });
  await open(root, "planner");
  await settle();

  const section = tokensCard(root);
  expect(section.textContent).toContain("the accounts file is not valid");
  expect(section.textContent).not.toContain("Counting tokens");
});
