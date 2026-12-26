import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import process from "node:process";
import { expect, test } from "vitest";
import { buildGuide, readGuide, renderPage, slug } from "./siteGuide.js";

const root = process.cwd();
const page = (/** @type {string} */ text) => renderPage("p", `# T\n\n${text}`);

test("a heading gets the id GitHub gives it", () => {
  expect(slug("Use `claude` in a shell tab")).toBe("use-claude-in-a-shell-tab");
  expect(slug("messages: prefill only")).toBe("messages-prefill-only");
});

test("text that looks like markup stays text", () => {
  const { body } = page("Run <script>alert(1)</script> in <folder>\n");
  expect(body).not.toMatch(/<script|<folder/);
  expect(body).toContain("&lt;folder&gt;");
});

test("links go to the website's pages, and other files to GitHub", () => {
  expect(page("[a](tabs.md#open-a-tab)").body).toContain(
    'href="tabs.html#open-a-tab"',
  );
  expect(page("[r](../readme.md)").body).toContain(
    'href="https://github.com/Amritesh-878/Cerberus/blob/main/readme.md"',
  );
});

test("two headings with one id are refused", () => {
  expect(() => page("## Same\n\n## Same\n")).toThrow('"same"');
});

test("everything above the first heading can be searched", () => {
  const { intro, lead } = page(
    "Lead.\n\n| A |\n|---|\n| spinner |\n\n## One\n",
  );
  expect(lead).toBe("Lead.");
  expect(intro).toBe("Lead. A spinner");
  expect(buildGuide(root).get("search.js")).toContain("A small spinner");
});

test("the contents link every page of docs/guide", () => {
  const files = readdirSync(join(root, "docs", "guide"));
  const linked = readGuide(root).pages.map((p) => `${p.name}.md`);
  expect([...linked].sort()).toEqual([...files].sort());
  for (const p of readGuide(root).pages)
    expect(readFileSync(join(root, "docs", "guide.md"), "utf8")).toContain(
      `[${p.title}](guide/${p.name}.md)`,
    );
});

test("every link inside the guide leads somewhere", () => {
  const files = buildGuide(root);
  let links = 0;
  for (const [name, html] of files) {
    if (!name.endsWith(".html")) continue;
    expect(html).not.toContain("{{");
    for (const [, to = ""] of html.matchAll(/href="([^":]*)"/g)) {
      if (to.startsWith("../")) continue;
      const [file, id] = to.split("#");
      const target = files.get(file || name);
      expect(target, `${name} links ${to}`).toBeDefined();
      if (id) expect(target, `${name} links ${to}`).toContain(` id="${id}"`);
      links++;
    }
  }
  expect(links).toBeGreaterThan(200);
});

test("the readme's links into the guide lead somewhere", () => {
  const readme = readFileSync(join(root, "readme.md"), "utf8");
  const files = buildGuide(root);
  for (const [, name, id] of readme.matchAll(
    /\(docs\/guide\/([\w-]+)\.md(?:#([\w-]+))?\)/g,
  )) {
    const target = files.get(`${name ?? ""}.html`);
    expect(target, name).toBeDefined();
    if (id !== undefined) expect(target).toContain(` id="${id}"`);
  }
  expect(readme).not.toMatch(/docs\/guide\.md#/);
});
