/** Claude Code's question about a folder its account never trusted; it asks again at every start with that folder. */
const PROMPT = "thissessionhasn'tworkedherebefore";
/** A long path wraps over at most this many rows of a narrow pane. */
const MOST_ROWS = 8;

/** Box borders, slashes and case evened out, and spaces kept, so two folders that differ by one stay apart. */
function spaced(text: string): string {
  return text
    .replace(/[\u2500-\u257f]/g, "")
    .replace(/\\/g, "/")
    .trim()
    .replace(/\/+$/, "")
    .toLowerCase();
}

// Spaces and box borders go, since a wrapped row is padded and a dialog may be framed.
function bare(text: string): string {
  return text
    .replace(/[\s\u2500-\u257f]/g, "")
    .replace(/\u2019/g, "'")
    .replace(/\\/g, "/")
    .toLowerCase();
}

/** The folder in `dirs` that the trust prompt on screen asks about, when it is one of them. */
export function promptedFolder(
  lines: readonly string[],
  dirs: readonly string[],
): string | undefined {
  const rows = lines.map(bare);
  if (!rows.join("").includes(PROMPT)) return undefined;
  const whole = lines.map(spaced);
  const exact = dirs.find((dir) => whole.includes(spaced(dir)));
  if (exact !== undefined) return exact;
  const wrapped = dirs.filter((dir) => {
    const path = bare(dir).replace(/\/+$/, "");
    return rows.some((_, start) => {
      let joined = "";
      for (const row of rows.slice(start, start + MOST_ROWS)) {
        joined += row;
        if (joined.replace(/\/+$/, "") === path) return true;
        if (!path.startsWith(joined)) return false;
      }
      return false;
    });
  });
  return wrapped.length === 1 ? wrapped[0] : undefined;
}

/** Whether Antigravity's question about the tab's own folder is on screen; it never asks about an extra one. */
export function agyAsksTrust(lines: readonly string[]): boolean {
  const screen = lines.map(bare).join("");
  return (
    screen.includes("doyoutrustthecontentsofthisproject?") &&
    screen.includes("yes,itrustthisfolder")
  );
}

export const AGY_TRUST_HINT =
  "Antigravity asks this once for each folder and remembers a Yes. A folder inside a trusted one counts as a new one.";

/** The line under the tab that says how to stop the question. */
export function trustHint(account: string): string {
  return `${account} hasn't trusted this folder yet. Open a ${account} tab in it once and accept trust to stop this question.`;
}
