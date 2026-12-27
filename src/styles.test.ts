import { expect, test } from "vitest";

import screens from "./index.css?raw";
import shared from "./ui/ui.css?raw";

const sources = import.meta.glob<string>(
  ["./**/*.{ts,tsx}", "!./**/*.test.{ts,tsx}", "!./harness.tsx"],
  { query: "?raw", import: "default", eager: true },
);

const css = `${shared}\n${screens}`;

// Classes the page never writes itself: xterm.js adds them to its own DOM.
const OUTSIDE = /^xterm-/;

/** Every class name a selector in `text` uses, comments left out. */
function classesIn(text: string): Set<string> {
  const rules = text.replace(/\/\*[\s\S]*?\*\//g, "");
  return new Set(
    [...rules.matchAll(/\.(-?[_a-zA-Z][\w-]*)/g)].map((m) => m[1] ?? ""),
  );
}

test("every class the stylesheet styles is written by some source file", () => {
  // Comments left out, so a class named only in one never counts as written.
  const code = Object.values(sources)
    .join("\n")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/(^|[^:])\/\/.*$/gm, "$1");
  const unused = [...classesIn(css)].filter(
    (name) =>
      !OUTSIDE.test(name) &&
      !new RegExp(`(?<![\\w-])${name}(?![\\w-])`).test(code),
  );

  expect(unused).toEqual([]);
});

test("class names come from selectors, never from comments", () => {
  expect(classesIn(".a-b:hover, .c > .d { color: red } /* .e */")).toEqual(
    new Set(["a-b", "c", "d"]),
  );
});

test("a held press stops selection on WebKit too, whatever the text asks for", () => {
  const rule = /:root\.pressed \* \{([^}]*)\}/.exec(css)?.[1] ?? "";

  expect(rule).toContain("-webkit-user-select: none !important");
  expect(rule).toContain(" user-select: none !important");
});
