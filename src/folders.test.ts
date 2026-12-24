import { expect, test } from "vitest";

import { sameFolder } from "./folders";

test("folders differing only by case are one on Windows and macOS and two on Linux", () => {
  const [a, b] = ["/home/a/.claude-Work", "/home/a/.claude-work"];

  expect(sameFolder(a, b, "other")).toBe(true);
  expect(sameFolder(a, b, "mac")).toBe(true);
  expect(sameFolder(a, b, "linux")).toBe(false);
});

test("a trailing slash never matters, and a backslash is a separator only on Windows", () => {
  for (const platform of ["other", "mac", "linux"] as const)
    expect(sameFolder("/work/repo/", "/work/repo", platform)).toBe(true);
  const [a, b] = [String.raw`C:\code\p1`, "c:/code/p1/"];
  expect(sameFolder(a, b, "other")).toBe(true);
  expect(sameFolder(String.raw`/w/a\b`, "/w/a/b", "mac")).toBe(false);
  expect(sameFolder(String.raw`/w/a\b`, "/w/a/b", "linux")).toBe(false);
});
