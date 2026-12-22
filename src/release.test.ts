import { expect, test } from "vitest";

import workflow from "../.github/workflows/release.yml?raw";

test("the release workflow pins every action by commit", () => {
  const uses = [...workflow.matchAll(/^\s*(?:- )?uses: (.+)$/gm)].map(
    (found) => found[1] ?? "",
  );

  expect(uses.length).toBeGreaterThan(5);
  expect(uses.filter((u) => !/^[\w./-]+@[0-9a-f]{40}( #.*)?$/.test(u))).toEqual(
    [],
  );
});

test("only a tag's push gets the signing key", () => {
  const secrets = workflow
    .split("\n")
    .filter((line) => line.includes("secrets."));

  expect(secrets.length).toBe(2);
  for (const line of secrets)
    expect(line).toMatch(/\$\{\{ github\.event_name == 'push' && secrets\./);
});
