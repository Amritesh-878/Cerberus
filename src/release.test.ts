import { expect, test } from "vitest";

import gate from "../.github/workflows/gate.yml?raw";
import workflow from "../.github/workflows/release.yml?raw";
import localGate from "../scripts/gate.js?raw";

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

test("a release's text is its written notes, checked before anything is built", () => {
  const [, build = ""] = workflow.split(/^ {2}build:$/m);

  expect(workflow).toContain('node scripts/releaseNotes.js "$TAG"');
  expect(build.trimStart()).toMatch(/^needs: notes\n/);
  expect(workflow).toContain(
    '--notes-file "docs/releases/${GITHUB_REF_NAME#v}.md"',
  );
  expect(workflow).not.toMatch(/generate-notes|NOTES:/);
});

test("the gate checks for the notes too, here and on GitHub", () => {
  expect(gate).toContain("run: node scripts/releaseNotes.js\n");
  expect(localGate).toContain('["node", ["scripts/releaseNotes.js"], "."]');
});
