/** Claude Code's question about a folder its account never trusted; it asks again at every start with that folder. */
const PROMPT = "thissessionhasn'tworkedherebefore";
/** A long path wraps over at most this many rows of a narrow pane. */
const MOST_ROWS = 8;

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
  return dirs.find((dir) => {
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
}

/** The line under the tab that says how to stop the question. */
export function trustHint(account: string): string {
  return `${account} hasn't trusted this folder yet. Open a ${account} tab in it once and accept trust to stop this question.`;
}
