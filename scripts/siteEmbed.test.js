import { Buffer } from "node:buffer";
import { existsSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import process from "node:process";
import { expect, test } from "vitest";
import { ORIGIN } from "./siteEmbed.js";
import { buildSite } from "./siteGuide.js";

const root = process.cwd();
const built = buildSite(root);
const read = (/** @type {string} */ path) =>
  readFileSync(join(root, path), "utf8");
const pages = new Map([
  ["", read("site/index.html")],
  ...[...built].filter(([name]) => name.endsWith(".html")),
]);
const cards = [...built].filter(([name]) => name.startsWith("embeds/"));

/** Whether an address of the site is a file that is kept or built. @param {string} url */
function served(url) {
  const path = url.slice(ORIGIN.length + 1).split("#")[0] ?? "";
  const file = path === "" || path.endsWith("/") ? `${path}index.html` : path;
  return built.has(file) || existsSync(join(root, "site", file));
}

/** @param {string} html @param {RegExp} tag */
const only = (html, tag) => {
  const found = [...html.matchAll(tag)];
  expect(found, String(tag)).toHaveLength(1);
  return found[0]?.[1] ?? "";
};

test("every card is within Discord's 3,000 bytes, and has its page's text and buttons", () => {
  expect(cards).toHaveLength(pages.size);
  for (const [name, json] of cards)
    expect(Buffer.byteLength(json), name).toBeLessThan(3000);
  const home = built.get("embeds/home.json") ?? "";
  for (const label of ["Download", "Guide", "Source code"])
    expect(home).toContain(`"label":"${label}"`);
  for (const system of ["windows", "macos", "linux"])
    expect(built.get("guide/install.html")).toContain(`id="${system}"`);
  for (const label of ["Windows", "macOS", "Linux", "Report a problem"])
    expect(home).toContain(`"label":"${label}"`);
  expect(built.get("embeds/guide/limits.json")).toContain(
    `# [Usage limits](${ORIGIN}/guide/limits.html)\\nA Claude plan has a 5-hour limit and a weekly one."`,
  );
});

test("every link and picture of a card leads somewhere", () => {
  for (const [name, json] of cards) {
    const urls = [...json.matchAll(/https:[^")]+/g)].map(([url]) => url);
    expect(urls.length, name).toBeGreaterThan(2);
    for (const url of urls)
      if (!url.startsWith("https://github.com/Amritesh-878/Cerberus"))
        expect(served(url), `${name} links ${url}`).toBe(true);
  }
});

test("every page points to its own card, address and description", () => {
  const seen = new Set();
  for (const [name, html] of pages) {
    const card = only(
      html,
      /rel="discord:component-embed"\s+type="application\/json"\s+href="([^"]+)"/g,
    );
    expect(built.has(card.slice(ORIGIN.length + 1)), card).toBe(true);
    const url = only(html, /<link rel="canonical" href="([^"]+)"/g);
    expect(url).toBe(`${ORIGIN}/${name.replace(/index\.html$/, "")}`);
    expect(only(html, /property="og:url" content="([^"]+)"/g)).toBe(url);
    for (const key of ["title", "description"])
      seen.add(
        only(
          html,
          new RegExp(`property="og:${key}"\\s+content="([^"]+)"`, "g"),
        ),
      );
    expect(html).toContain('name="twitter:card" content="summary_large_image"');
    seen.add(card).add(url);
  }
  expect(seen.size).toBe(pages.size * 4);
});

test("the preview picture is 1200 by 630 and small", () => {
  for (const html of pages.values())
    expect(only(html, /property="og:image"\s+content="([^"]+)"/g)).toBe(
      `${ORIGIN}/img/preview.png`,
    );
  const file = join(root, "site", "img", "preview.png");
  const png = readFileSync(file);
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([1200, 630]);
  expect(statSync(file).size).toBeLessThan(300_000);
});

test("the sitemap has every page, and robots.txt names it", () => {
  const map = built.get("sitemap.xml") ?? "";
  for (const name of pages.keys())
    expect(map).toContain(
      `<loc>${ORIGIN}/${name.replace(/index\.html$/, "")}</loc>`,
    );
  expect(read("site/robots.txt")).toContain(`Sitemap: ${ORIGIN}/sitemap.xml`);
});

test("no page has a style or script of its own, which its content policy refuses", () => {
  for (const [name, html] of [...pages, ["404", read("site/404.html")]]) {
    expect(html, name).toContain("default-src 'none'");
    expect(html, name).not.toMatch(/\sstyle="|<style|\son\w+="|<script>/);
  }
});

test("the site's workflow builds the cards, and runs when they change", () => {
  const flow = read(".github/workflows/site.yml");
  expect(flow).toContain("run: node scripts/siteGuide.js");
  expect(flow).toContain("- scripts/siteEmbed.js");
});
