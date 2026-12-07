import type { Platform } from "./keys";

/** How the program in a pane reads a path: its shell's quoting, or as it is for a chat or another program. */
export type PathQuoting =
  "powershell" | "cmd" | "posix" | "csh" | "fish" | "plain";

// Characters every shell reads as part of a word, so a path made only of them needs no quotes.
const PLAIN_WORD = /^[\p{L}\p{N}_\-.:/,+@%=]+$/u;
// For the Windows shells: backslashes separate folders, and `,` `=` `@` split or change a word in cmd or PowerShell.
const PLAIN_WINDOWS_WORD = /^[\p{L}\p{N}_\-.:/\\+]+$/u;
// PowerShell also ends a single-quoted string at a typographic single quote.
const POWERSHELL_QUOTES = /['‘’‚‛]/g;

/** The path as the program reads it as one word. */
export function quotePath(path: string, quoting: PathQuoting): string {
  switch (quoting) {
    case "powershell":
      return PLAIN_WINDOWS_WORD.test(path)
        ? path
        : `'${path.replace(POWERSHELL_QUOTES, (q) => q + q)}'`;
    case "cmd":
      // Windows paths cannot hold a double quote, so quoting is enough.
      return PLAIN_WINDOWS_WORD.test(path) ? path : `"${path}"`;
    case "csh":
      // csh and tcsh expand `!` even inside single quotes unless it is escaped.
      return PLAIN_WORD.test(path)
        ? path
        : `'${path.replace(/'/g, `'\\''`).replace(/!/g, "\\!")}'`;
    case "posix":
      return PLAIN_WORD.test(path) ? path : `'${path.replace(/'/g, `'\\''`)}'`;
    case "fish":
      return PLAIN_WORD.test(path)
        ? path
        : `'${path.replace(/[\\']/g, (c) => `\\${c}`)}'`;
    case "plain":
      return /[\s"]/u.test(path) ? `"${path.replace(/"/g, '\\"')}"` : path;
  }
}

/** What a drop types: each path quoted, separated and followed by a space; a path with a control character is left out, so no drop can carry an Enter. */
export function dropText(
  paths: readonly string[],
  quoting: PathQuoting,
): string {
  const typed = paths
    .filter((path) => path !== "" && !/\p{Cc}/u.test(path))
    .map((path) => quotePath(path, quoting));
  return typed.length === 0 ? "" : `${typed.join(" ")} `;
}

/** The drop's point in CSS pixels: Windows reports physical pixels, macOS and Linux the view's own points (wry passes them on unscaled, though Tauri types them as physical). */
export function dropPoint(
  position: { x: number; y: number },
  platform: Platform,
  pixelRatio: number,
): { x: number; y: number } {
  const scale = platform === "other" && pixelRatio > 0 ? pixelRatio : 1;
  return { x: position.x / scale, y: position.y / scale };
}

/** The tab whose terminal pane is at the point, or `undefined` over anything else. */
export function paneAt(hit: Element | null): number | undefined {
  const pane = hit?.closest<HTMLElement>(".tab-view[data-tab]");
  if (!pane?.classList.contains("shown")) return undefined;
  const id = Number(pane.dataset.tab);
  return Number.isInteger(id) ? id : undefined;
}
