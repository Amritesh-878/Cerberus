// Builds what the website doesn't keep in git: site/guide/ from docs/guide.md and docs/guide/, the link cards and the sitemap.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import process from "node:process";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Marked } from "marked";
import { buildEmbeds, embedPath, guideUrl, ORIGIN } from "./siteEmbed.js";

const REPO = "https://github.com/Amritesh-878/Cerberus";

/**
 * @typedef {{ depth: number, id: string, html: string, text: string }} Section
 * @typedef {{ name: string, title: string, lead: string, intro: string, body: string, sections: Section[], group: string }} Page
 */

/** @param {string} text */
const escape = (text) =>
  text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");

/** @param {string} html */
const plain = (html) =>
  html
    .replace(/<\/?(?:a|code|em|strong)\b[^>]*>/g, "")
    .replace(/<[^>]*>/g, " ")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&#39;", "'")
    .replaceAll("&amp;", "&")
    .replace(/\s+/g, " ")
    .trim();

/**
 * The id GitHub gives a heading, so the guide's own links work in both places.
 * @param {string} text
 */
export function slug(text) {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .trim()
    .replace(/\s/g, "-");
}

/**
 * One Markdown file as a page.
 * @param {string} name the file's name without `.md`
 * @param {string} markdown
 * @returns {Omit<Page, "group">}
 */
export function renderPage(name, markdown) {
  /** @type {Omit<Section, "text">[]} */
  const heads = [];
  let title = "";
  const marked = new Marked({
    walkTokens(token) {
      if (token.type !== "link") return;
      if (token.href.startsWith("../"))
        token.href = `${REPO}/blob/main/${token.href.slice(3)}`;
      else if (!token.href.includes("://"))
        token.href = token.href
          .replace(/^guide\//, "")
          .replace(/\.md(?=#|$)/, ".html");
    },
    renderer: {
      heading({ tokens, depth, text }) {
        const html = this.parser.parseInline(tokens);
        if (depth === 1) {
          title = plain(html);
          return "";
        }
        const id = slug(text);
        if (heads.some((s) => s.id === id))
          throw new Error(`Two headings of ${name}.md have the id "${id}".`);
        heads.push({ depth, id, html });
        const tag = `h${String(depth)}`;
        return `<${tag} id="${id}"><a href="#${id}">${html}</a></${tag}>\n`;
      },
      // The guide has no markup of its own, so anything that looks like it is text.
      html: ({ text }) => escape(text),
    },
  });
  const body = String(marked.parse(markdown))
    .replaceAll("<table>", '<div class="wide-table" tabindex="0"><table>')
    .replaceAll("</table>", "</table></div>");
  if (title === "") throw new Error(`${name}.md has no title.`);
  const parts = body.split(/(?=<h[2-6] id=")/);
  const intro = parts[0]?.startsWith("<h") ? "" : plain(parts.shift() ?? "");
  const sections = heads.map((head, i) => ({
    ...head,
    text: plain((parts[i] ?? "").replace(/^<h\d.*?<\/h\d>/s, "")),
  }));
  const lead = plain(/<p>(.*?)<\/p>/s.exec(body)?.[1] ?? "");
  return { name, title, lead, intro, body, sections };
}

/**
 * Every page, in the order the contents in docs/guide.md link them.
 * @param {string} root
 * @returns {{ index: Omit<Page, "group">, pages: Page[] }}
 */
export function readGuide(root) {
  const contents = readFileSync(join(root, "docs", "guide.md"), "utf8");
  const index = renderPage("index", contents);
  /** @type {Page[]} */
  const pages = [];
  let group = "";
  for (const line of contents.split(/\r?\n/)) {
    group = /^## (.+)$/.exec(line)?.[1] ?? group;
    const name = /^- \[[^\]]+\]\(guide\/([\w-]+)\.md\)/.exec(line)?.[1];
    if (name === undefined) continue;
    const file = join(root, "docs", "guide", `${name}.md`);
    pages.push({ ...renderPage(name, readFileSync(file, "utf8")), group });
  }
  return { index, pages };
}

/** @param {Page[]} pages @param {string} current */
function menu(pages, current) {
  let html = "";
  for (const group of new Set(pages.map((p) => p.group))) {
    html += `<li><b>${escape(group)}</b><ul>`;
    for (const p of pages.filter((one) => one.group === group)) {
      const here = p.name === current;
      html += `<li><a href="${p.name}.html"${here ? ' aria-current="page"' : ""}>${escape(p.title)}</a></li>`;
    }
    html += "</ul></li>";
  }
  return html;
}

/** @param {Section[]} sections */
function onThisPage(sections) {
  const parts = sections.filter((s) => s.depth === 2);
  if (parts.length < 2) return "";
  const links = parts
    .map((s) => `<li><a href="#${s.id}">${s.html}</a></li>`)
    .join("");
  return `<nav class="parts" id="parts" aria-label="On this page"><b>On this page</b><ul>${links}</ul></nav>`;
}

/**
 * The files of site/guide/ by name.
 * @param {string} root
 * @returns {Map<string, string>}
 */
export function buildGuide(root) {
  const { index, pages } = readGuide(root);
  const template = readFileSync(
    join(root, "site", "guide.template.html"),
    "utf8",
  );
  /** @param {Omit<Page, "group">} page @param {string} body @param {string} next */
  const fill = (page, body, next) =>
    // Through functions, since "$" in the text would mean something in a plain replacement.
    template
      .replaceAll("{{title}}", () => escape(page.title))
      .replaceAll("{{lead}}", () => escape(page.lead))
      .replaceAll("{{url}}", () => guideUrl(page.name))
      .replace(
        "{{embed}}",
        () => `${ORIGIN}/${embedPath(`guide/${page.name}`)}`,
      )
      .replace("{{menu}}", () => menu(pages, page.name))
      .replace("{{body}}", () => body)
      .replace("{{parts}}", () => onThisPage(page.sections))
      .replace("{{next}}", () => next);

  /** @type {Map<string, string>} */
  const files = new Map();
  let list = index.body;
  for (const p of pages)
    list = list.replace(
      new RegExp(`(<a href="${p.name}\\.html">.*?</a>)`),
      (link) => `${link}<span>${escape(p.lead)}</span>`,
    );
  files.set("index.html", fill(index, `<div class="index">${list}</div>`, ""));
  pages.forEach((page, i) => {
    /** @param {Page | undefined} to @param {string} label */
    const step = (to, label) =>
      to === undefined
        ? "<span></span>"
        : `<a href="${to.name}.html"><span>${label}</span>${escape(to.title)}</a>`;
    const next = step(pages[i - 1], "Previous") + step(pages[i + 1], "Next");
    files.set(`${page.name}.html`, fill(page, page.body, next));
  });
  const found = pages.flatMap((p) => [
    { page: p.title, href: `${p.name}.html`, title: p.title, text: p.intro },
    ...p.sections.map((s) => ({
      page: p.title,
      href: `${p.name}.html#${s.id}`,
      title: plain(s.html),
      text: s.text,
    })),
  ]);
  files.set("search.js", `const GUIDE = ${JSON.stringify(found)};\n`);
  return files;
}

/**
 * Every built file by its path from the site's root.
 * @param {string} root
 * @returns {Map<string, string>}
 */
export function buildSite(root) {
  const { index, pages } = readGuide(root);
  /** @type {Map<string, string>} */
  const files = buildEmbeds([index, ...pages]);
  for (const [name, text] of buildGuide(root)) files.set(`guide/${name}`, text);
  const urls = [
    `${ORIGIN}/`,
    ...[index, ...pages].map((p) => guideUrl(p.name)),
  ];
  files.set(
    "sitemap.xml",
    `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${urls.map((url) => `  <url><loc>${url}</loc></url>\n`).join("")}</urlset>
`,
  );
  return files;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const root = fileURLToPath(new URL("..", import.meta.url));
  for (const [name, text] of buildSite(root)) {
    const file = join(root, "site", name);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, text);
  }
}
