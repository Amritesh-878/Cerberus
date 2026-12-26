// @vitest-environment node
import { spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import process from "node:process";

import { afterEach, beforeEach, expect, test } from "vitest";

import config from "../vite.config.ts";

const ROOT = join(import.meta.dirname, "..");
const NOTES =
  "Thanks.\n\n## New\n\n- **One** thing\n\n## Install\n\nRun the setup.\n";

let repo = "";

function put(file, text) {
  mkdirSync(dirname(join(repo, file)), { recursive: true });
  writeFileSync(join(repo, file), text);
}

function run(script, args = [], env = {}) {
  const done = spawnSync(
    process.execPath,
    [join(ROOT, "scripts", script), ...args],
    {
      cwd: repo,
      encoding: "utf8",
      env: { ...process.env, GITHUB_ACTIONS: "", ...env },
    },
  );
  return { code: done.status, out: done.stdout, err: done.stderr.trim() };
}

const GITHUB = {
  GITHUB_SERVER_URL: "https://github.com",
  GITHUB_REPOSITORY: "someone/app",
};

function putInstallers() {
  for (const name of [
    "App_1.2.0_x64-setup.exe",
    "App.app.tar.gz",
    "App_1.2.0_amd64.AppImage",
  ]) {
    put(`installer/${name}`, "bytes");
    put(`installer/${name}.sig`, `sig of\n${name}\n`);
  }
}

beforeEach(() => {
  repo = mkdtempSync(join(tmpdir(), "release-notes-"));
  put("package.json", '{"version":"1.2.0"}');
  put("src-tauri/tauri.conf.json", '{"version":"1.2.0"}');
});

afterEach(() => {
  rmSync(repo, { recursive: true });
});

test("a version with notes passes, by its own number or by a tag", () => {
  put("docs/releases/1.2.0.md", NOTES);
  put("docs/releases/1.3.0-beta.1.md", NOTES);

  expect(run("releaseNotes.js").code).toBe(0);
  // As the workflow passes it on a manual run.
  expect(run("releaseNotes.js", [""]).code).toBe(0);
  expect(run("releaseNotes.js", ["v1.2.0"]).code).toBe(0);
  expect(run("releaseNotes.js", ["v1.3.0-beta.1"]).code).toBe(0);
});

test("a version with no notes fails with one line that names the file to write", () => {
  put("docs/releases/1.2.0.md", NOTES);

  expect(run("releaseNotes.js", ["v1.3.0-beta.1"])).toEqual({
    code: 1,
    out: "",
    err: "Version 1.3.0-beta.1 has no release notes. Write them in docs/releases/1.3.0-beta.1.md.",
  });
  expect(
    run("releaseNotes.js", ["v1.3.0"], { GITHUB_ACTIONS: "true" }).err,
  ).toMatch(/^::error::Version 1\.3\.0 has no release notes\./);
});

test("notes that are empty, or lack a part, fail", () => {
  for (const [text, reason] of [
    ["", 'has no "## Install" heading'],
    ["## New\n\n- One\n", 'has no "## Install" heading'],
    ["\n## Install\n\nRun it.\n", 'says nothing before "## Install"'],
  ]) {
    put("docs/releases/1.2.0.md", text);
    const { code, err } = run("releaseNotes.js");
    expect(code).toBe(1);
    expect(err).toContain(reason);
  }
});

test("two versions in one build fail, since About would show one's notes under the other", () => {
  put("docs/releases/1.2.0.md", NOTES);
  put("src-tauri/tauri.conf.json", '{"version":"1.1.9"}');

  const { code, err } = run("releaseNotes.js");

  expect(code).toBe(1);
  expect(err).toContain("package.json is version 1.2.0");
});

test("a tag that is no version reads no file", () => {
  const { code, err } = run("releaseNotes.js", ["v../../secret"]);

  expect(code).toBe(1);
  expect(err).toBe('"../../secret" is not a version.');
});

test("latest.json has the notes before Install, a link to the rest, and each download signed", () => {
  put("docs/releases/1.2.0.md", NOTES.replaceAll("\n", "\r\n"));
  putInstallers();

  expect(run("latestJson.js", ["v1.2.0"], GITHUB)).toMatchObject({
    code: 0,
    err: "",
  });

  const latest = JSON.parse(
    readFileSync(join(repo, "installer/latest.json"), "utf8"),
  );
  const base = "https://github.com/someone/app/releases";
  expect(latest).toEqual({
    version: "1.2.0",
    notes: `Thanks.\r\n\r\n## New\r\n\r\n- **One** thing\n\n[Full notes](${base}/tag/v1.2.0)`,
    pub_date: expect.stringMatching(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/),
    platforms: {
      "windows-x86_64": {
        url: `${base}/download/v1.2.0/App_1.2.0_x64-setup.exe`,
        signature: "sigofApp_1.2.0_x64-setup.exe",
      },
      "darwin-aarch64": {
        url: `${base}/download/v1.2.0/App.app.tar.gz`,
        signature: "sigofApp.app.tar.gz",
      },
      "linux-x86_64": {
        url: `${base}/download/v1.2.0/App_1.2.0_amd64.AppImage`,
        signature: "sigofApp_1.2.0_amd64.AppImage",
      },
    },
  });
});

test("a missing or doubled download fails, and writes no latest.json", () => {
  put("docs/releases/1.2.0.md", NOTES);
  putInstallers();
  put("installer/Other_1.2.0_x64-setup.exe", "bytes");
  expect(run("latestJson.js", ["v1.2.0"], GITHUB)).toMatchObject({
    code: 1,
    err: "Expected one *-setup.exe and its .sig, found 2.",
  });

  rmSync(join(repo, "installer/Other_1.2.0_x64-setup.exe"));
  rmSync(join(repo, "installer/App.app.tar.gz.sig"));
  expect(run("latestJson.js", ["v1.2.0"], GITHUB).code).toBe(1);
  expect(existsSync(join(repo, "installer/latest.json"))).toBe(false);
});

test("a prerelease, or a build with no signatures, gets no latest.json and still passes", () => {
  putInstallers();
  const prerelease = run("latestJson.js", ["v1.2.0-beta.1"], GITHUB);
  expect(prerelease.code).toBe(0);
  expect(prerelease.out).toContain("is a prerelease");

  rmSync(join(repo, "installer"), { recursive: true });
  put("installer/App_1.2.0_x64-setup.exe", "bytes");
  const unsigned = run("latestJson.js", ["v1.2.0"], GITHUB);
  expect(unsigned.code).toBe(0);
  expect(unsigned.out).toContain("::warning::No update signatures");

  expect(existsSync(join(repo, "installer/latest.json"))).toBe(false);
});

test("the app is built with the notes of its own version, without the Install part", () => {
  const { version } = JSON.parse(
    readFileSync(join(ROOT, "package.json"), "utf8"),
  );
  const file = readFileSync(join(ROOT, `docs/releases/${version}.md`), "utf8");

  const built = JSON.parse(config({ mode: "test" }).define.__RELEASE_NOTES__);

  expect(built).not.toBe("");
  expect(file.startsWith(built)).toBe(true);
  expect(built).not.toContain("## Install");
});
