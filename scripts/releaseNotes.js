// The written notes of each version, docs/releases/<version>.md: for the release, its latest.json and the app itself.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import process from "node:process";
import { pathToFileURL } from "node:url";

/** @param {string} root @param {string} file @returns {string} */
function jsonVersion(root, file) {
  return JSON.parse(readFileSync(join(root, file), "utf8")).version;
}

/**
 * The version being built; the app shows one file's version over the other's notes, so the two must agree.
 * @param {string} root
 */
export function appVersion(root) {
  const version = jsonVersion(root, "package.json");
  const shown = jsonVersion(root, "src-tauri/tauri.conf.json");
  if (version !== shown)
    throw new Error(
      `package.json is version ${version}, and src-tauri/tauri.conf.json is ${shown}. Make them the same.`,
    );
  return version;
}

/**
 * The part the app shows: everything before `## Install`.
 * @param {string} root
 * @param {string} version
 */
export function notesFor(root, version) {
  if (!/^\d+\.\d+\.\d+(-[\w.-]+)?$/.test(version))
    throw new Error(`"${version}" is not a version.`);
  const file = `docs/releases/${version}.md`;
  let text;
  try {
    text = readFileSync(join(root, file), "utf8");
  } catch (error) {
    if (/** @type {NodeJS.ErrnoException} */ (error).code !== "ENOENT")
      throw error;
    throw new Error(
      `Version ${version} has no release notes. Write them in ${file}.`,
      { cause: error },
    );
  }
  const install = /^## Install[ \t]*\r?$/m.exec(text);
  if (install === null)
    throw new Error(`${file} has no "## Install" heading. Add that part.`);
  const notes = text.slice(0, install.index).trim();
  if (notes === "")
    throw new Error(`${file} says nothing before "## Install".`);
  return notes;
}

/**
 * Runs a script's work, and turns what it throws into one plain line and a failed step.
 * @param {string} script the script's `import.meta.url`
 * @param {(args: string[]) => void} work
 */
export function asCommand(script, work) {
  if (script !== pathToFileURL(process.argv[1] ?? "").href) return;
  try {
    work(process.argv.slice(2));
  } catch (error) {
    // GitHub shows a line with this mark on the run's page.
    const mark = process.env.GITHUB_ACTIONS === "true" ? "::error::" : "";
    console.error(mark + (error instanceof Error ? error.message : error));
    process.exitCode = 1;
  }
}

// `node scripts/releaseNotes.js [tag]`: without a tag, the version in package.json.
asCommand(import.meta.url, ([tag]) => {
  const root = process.cwd();
  const version = tag ? tag.replace(/^v/, "") : appVersion(root);
  notesFor(root, version);
  console.log(`release notes for ${version}: found`);
});
