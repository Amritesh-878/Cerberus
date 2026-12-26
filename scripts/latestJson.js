// Writes installer/latest.json, which installed copies read from the newest published release.
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import process from "node:process";

import { asCommand, notesFor } from "./releaseNotes.js";

const PLATFORMS = {
  "windows-x86_64": "-setup.exe",
  "darwin-aarch64": ".app.tar.gz",
  "linux-x86_64": ".AppImage",
};

/**
 * @param {string} root the repo, with the installers and their signatures in `installer`
 * @param {string} tag
 * @param {string} repo the repo's address on GitHub
 * @param {Date} now
 */
export function latestJson(root, tag, repo, now) {
  const version = tag.replace(/^v/, "");
  const folder = join(root, "installer");
  const names = readdirSync(folder);
  const platforms = Object.entries(PLATFORMS).map(([platform, ending]) => {
    const [name, ...more] = names.filter((n) => n.endsWith(ending));
    if (!name || more.length > 0 || !existsSync(join(folder, `${name}.sig`)))
      throw new Error(
        `Expected one *${ending} and its .sig, found ${String(name ? 1 + more.length : 0)}.`,
      );
    const signature = readFileSync(join(folder, `${name}.sig`), "utf8");
    return [
      platform,
      {
        url: `${repo}/releases/download/${tag}/${name}`,
        signature: signature.replace(/\s/g, ""),
      },
    ];
  });
  return {
    version,
    notes: `${notesFor(root, version)}\n\n[Full notes](${repo}/releases/tag/${tag})`,
    pub_date: now.toISOString().replace(/\.\d+Z$/, "Z"),
    platforms: Object.fromEntries(platforms),
  };
}

// `node scripts/latestJson.js <tag>`
asCommand(import.meta.url, ([tag = ""]) => {
  const root = process.cwd();
  const { GITHUB_SERVER_URL: server, GITHUB_REPOSITORY: name } = process.env;
  if (!server || !name)
    throw new Error("GITHUB_SERVER_URL and GITHUB_REPOSITORY must be set.");
  if (!readdirSync(join(root, "installer")).some((n) => n.endsWith(".sig"))) {
    console.log(
      "::warning::No update signatures, so no latest.json: installed copies are not offered this release.",
    );
    return;
  }
  if (tag.includes("-")) {
    console.log(`::notice::${tag} is a prerelease, so it gets no latest.json.`);
    return;
  }
  const latest = latestJson(root, tag, `${server}/${name}`, new Date());
  const text = `${JSON.stringify(latest, null, 2)}\n`;
  writeFileSync(join(root, "installer", "latest.json"), text);
  console.log(text);
});
