import { afterEach, expect, test } from "vitest";

import { PALETTE } from "./accounts";
import { tagLetter } from "./AccountTag";
import { cleanup, renderApp, SAVED } from "./harness";
import css from "./index.css?raw";

afterEach(cleanup);

test.each([
  ["work", "W"],
  ["  personal", "P"],
  ["éva", "É"],
  ["Ωmega", "Ω"],
  ["東京", "東"],
  ["👩‍💻 dev", "👩‍💻"],
  ["ßeta", "S"],
  ["7th", "7"],
  ["", "?"],
])("the tag for %j shows %s", (name, letter) => {
  expect(tagLetter(name)).toBe(letter);
});

type Rgb = readonly number[];

function rgb(hex: string): Rgb {
  return [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
}

function mix(color: Rgb, under: Rgb, percent: number): Rgb {
  const share = percent / 100;
  return color.map((v, i) => v * share + (under[i] ?? 0) * (1 - share));
}

function luminance(color: Rgb): number {
  const [r = 0, g = 0, b = 0] = color.map((v) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: Rgb, b: Rgb): number {
  const [dark = 0, light = 0] = [luminance(a), luminance(b)].sort(
    (x, y) => x - y,
  );
  return (light + 0.05) / (dark + 0.05);
}

/** How much of the account's colour the rule for `selector` mixes into `property`; plain colour is all of it. */
function share(selector: string, property: string): number {
  const at = css.indexOf(`${selector} {`);
  const rule = css.slice(at, css.indexOf("}", at));
  const value =
    new RegExp(`\\s${property}: ([^;]+);`).exec(rule)?.[1] ?? "missing";
  if (value === "var(--account)") return 100;
  const percent = /var\(--account\) (\d+)%, var\(--side\)/.exec(value)?.[1];
  if (percent === undefined) throw new Error(`${selector} ${value}`);
  return Number(percent);
}

test.each([".account-tag[data-letter]", ".account-tag.faint"])(
  "every colour's letter reads at 4.5:1 or more on %s",
  (selector) => {
    const side = rgb(/--side: (#\w{6});/.exec(css)?.[1] ?? "");
    for (const { name, hex } of PALETTE) {
      const letter = mix(rgb(hex), side, share(selector, "color"));
      const box = mix(rgb(hex), side, share(selector, "background"));
      expect(contrast(letter, box), name).toBeGreaterThanOrEqual(4.5);
    }
  },
);

test("with one account set up no tag shows anywhere", async () => {
  const one = {
    ...SAVED,
    accounts: SAVED.accounts.slice(1),
    panel: { ...SAVED.panel, open: true },
  };
  const tab = {
    id: 3,
    projectId: 1,
    parentId: null,
    title: "planner",
    program: "claude",
    cwd: String.raw`C:\code\alpha`,
    account: 1,
  };
  const tree = {
    projects: [{ id: 1, name: "alpha", folder: String.raw`C:\code\alpha` }],
    tabs: [tab],
    nextId: 4,
  };
  const tagsWith = async (profiles: typeof SAVED) => {
    const root = await renderApp(() => profiles, {
      tree_load: () => ({ tree, notice: null }),
    });
    return root.querySelectorAll(".account-tag").length;
  };

  expect(await tagsWith(one)).toBe(0);
  await cleanup();
  expect(await tagsWith({ ...SAVED, panel: one.panel })).toBeGreaterThan(0);
});
