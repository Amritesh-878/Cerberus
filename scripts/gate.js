// The whole local gate in CI's order; stops at the first step that exits non-zero.
import { spawnSync } from "node:child_process";
import process from "node:process";

const STEPS = [
  ["node", ["scripts/releaseNotes.js"], "."],
  ["pnpm", ["run", "lint"], "."],
  ["pnpm", ["run", "typecheck"], "."],
  ["pnpm", ["test"], "."],
  ["cargo", ["fmt", "--check"], "src-tauri"],
  ["cargo", ["clippy", "--all-targets", "--", "-D", "warnings"], "src-tauri"],
  ["cargo", ["test"], "src-tauri"],
];

for (const [program, args, cwd] of STEPS) {
  const line = [program, ...args].join(" ");
  console.log(`\n> ${line}`);
  // A shell finds pnpm.cmd on Windows; the arguments are fixed, so nothing is quoted from input.
  const run = spawnSync(line, { cwd, stdio: "inherit", shell: true });
  if (run.status !== 0) {
    console.error(`\ngate failed at: ${line} (exit ${String(run.status)})`);
    process.exit(run.status ?? 1);
  }
}
console.log("\ngate passed: every step exited 0");
