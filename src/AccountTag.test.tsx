import { afterEach, expect, test } from "vitest";

import { PALETTE } from "./accounts";
import { cleanup, open, ptyCore, renderApp, SAVED } from "./harness";
import css from "./index.css?raw";

afterEach(cleanup);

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

/** The rules between the braces after `selector`. */
function rule(selector: string): string {
  const at = css.indexOf(`${selector} {`);
  if (at < 0) throw new Error(`no rule for ${selector}`);
  return css.slice(at, css.indexOf("}", at));
}

function custom(name: string): Rgb {
  return rgb(new RegExp(`--${name}: (#\\w{6});`).exec(css)?.[1] ?? "");
}

test("every colour, and its quiet mix, shows at 3:1 or more on a plain, hovered and selected row", () => {
  expect(rule(".tab-icon.tinted svg")).toContain("color: var(--account);");
  const quiet = /var\(--account\) (\d+)%, var\(--side\)/.exec(
    rule(".tab-icon.tinted.faint svg"),
  )?.[1];
  const badge = /background: #(\w{3});/.exec(rule(".badge"))?.[1] ?? "";
  const rows = {
    plain: custom("side"),
    hover: custom("hover"),
    selected: custom("selected"),
    badge: rgb(`#${badge.replace(/./g, "$&$&")}`),
  };
  for (const { name, hex } of PALETTE) {
    for (const percent of [100, Number(quiet)]) {
      const icon = mix(rgb(hex), rows.plain, percent);
      for (const [row, back] of Object.entries(rows)) {
        expect(
          contrast(icon, back),
          `${name} at ${String(percent)}% on ${row}`,
        ).toBeGreaterThanOrEqual(3);
      }
    }
  }
});

test("names carry a Claude icon in the account's colour, and with one account set up nothing is coloured", async () => {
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
  const marks: number[] = [];
  const tagsWith = async (profiles: typeof SAVED) => {
    const root = await renderApp(() => profiles, {
      ...ptyCore().core,
      tree_load: () => ({ tree, notice: null }),
    });
    await open(root, "planner");
    const tags = root.querySelectorAll<HTMLElement>(".account-tag");
    marks.push(tags.length);
    const pill = root.querySelector<HTMLElement>(".account-pill .account-tag");
    if (pill) expect(pill.style.getPropertyValue("--account")).toBe("#7aa2c8");
    for (const tag of tags) {
      expect(tag.querySelector(".icon-claude")).not.toBeNull();
      expect(tag.textContent).toBe("");
    }
    return root.querySelectorAll(".account-tag, .tab-icon.tinted").length;
  };

  expect(await tagsWith(one)).toBe(0);
  await cleanup();
  expect(await tagsWith({ ...SAVED, panel: one.panel })).toBeGreaterThan(0);
  expect(marks[0]).toBe(0);
  expect(marks[1]).toBeGreaterThan(1);
});
