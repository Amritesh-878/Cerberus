import { expect, test } from "vitest";

import { parseNotes } from "./notesMarkdown";

const text = (value: string) => ({ kind: "text", text: value });

test("headings, lists and paragraphs become blocks, with a wrapped line joined to its own", () => {
  expect(
    parseNotes(
      "## What's new\n\nTwo things\nchanged.\n\n* one\n  goes on\n* two\n  * inner\n\n1. first\n2. second",
    ),
  ).toEqual([
    { kind: "heading", inlines: [text("What's new")] },
    { kind: "paragraph", inlines: [text("Two things changed.")] },
    {
      kind: "list",
      ordered: false,
      items: [
        { depth: 0, inlines: [text("one goes on")] },
        { depth: 0, inlines: [text("two")] },
        { depth: 1, inlines: [text("inner")] },
      ],
    },
    {
      kind: "list",
      ordered: true,
      items: [
        { depth: 0, inlines: [text("first")] },
        { depth: 0, inlines: [text("second")] },
      ],
    },
  ]);
});

test("bold, code and links are read inside a line, and bold may hold the others", () => {
  expect(
    parseNotes("**Tabs `resume`** see [the guide](https://a.dev/g) now"),
  ).toEqual([
    {
      kind: "paragraph",
      inlines: [
        {
          kind: "bold",
          inlines: [text("Tabs "), { kind: "code", text: "resume" }],
        },
        text(" see "),
        { kind: "link", text: "the guide", href: "https://a.dev/g" },
        text(" now"),
      ],
    },
  ]);
});

test("a bare address is a link without the full stop after it", () => {
  expect(parseNotes("in https://github.com/a/b/pull/1.")).toEqual([
    {
      kind: "paragraph",
      inlines: [
        text("in "),
        {
          kind: "link",
          text: "https://github.com/a/b/pull/1",
          href: "https://github.com/a/b/pull/1",
        },
        text("."),
      ],
    },
  ]);
});

test("a link that isn't http or https is only its text", () => {
  for (const href of ["javascript:alert(1)", "file:///C:/x.exe", "../x"]) {
    expect(parseNotes(`[open](${href})`)).toEqual([
      { kind: "paragraph", inlines: [text("open")] },
    ]);
  }
});

test("markers inside code stay as written, and HTML is text", () => {
  expect(parseNotes("`**x**` <img src=x>")).toEqual([
    {
      kind: "paragraph",
      inlines: [{ kind: "code", text: "**x**" }, text(" <img src=x>")],
    },
  ]);
  expect(parseNotes("```sh\n* not a list\n```")).toEqual([
    { kind: "code", text: "* not a list" },
  ]);
});

test("GitHub's hidden comment is dropped, and Windows line ends are read", () => {
  expect(parseNotes("<!-- generated -->\r\n## New\r\n* one\r\n")).toEqual([
    { kind: "heading", inlines: [text("New")] },
    {
      kind: "list",
      ordered: false,
      items: [{ depth: 0, inlines: [text("one")] }],
    },
  ]);
});
