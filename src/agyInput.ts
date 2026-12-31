import type { IBuffer, IBufferLine } from "@xterm/xterm";

/** A long path wraps over at most this many rows of a narrow pane. */
const MOST_ROWS = 20;
/** The palette's bright black, which Antigravity writes its hint in an empty input with. */
const GREY = 8;

/** The columns the cursor's pane may start at, outermost first: Antigravity's list of chats can stand to its left, and a draft can hold the same border. */
export function paneStarts(line: IBufferLine, cursor: number): number[] {
  const starts = [0];
  for (let x = 0; x <= cursor; x++)
    if (line.getCell(x)?.getChars() === "│") starts.push(x + 2);
  return starts;
}

/** The line above the input, and the one below it, which can end in how full the chat is; a draft's own lines are indented, so one of them never counts. */
function isEdge(line: IBufferLine, start: number): boolean {
  return /^─{3}.*─$/.test(line.translateToString(false, start).trimEnd());
}

function colour(line: IBufferLine, from: number): "none" | "grey" | "other" {
  let found: "none" | "grey" = "none";
  for (let x = from; x < line.length; x++) {
    const cell = line.getCell(x);
    if (!cell || cell.getChars().trim() === "") continue;
    if (!cell.isFgPalette() || cell.getFgColor() !== GREY) return "other";
    found = "grey";
  }
  return found;
}

/** The rows between the two edges around the cursor, in the pane that starts at `start`, and whether the cursor is in the first. */
function boxAround(buffer: IBuffer, start: number) {
  const cursor = buffer.baseY + buffer.cursorY;
  const edge = (step: 1 | -1) => {
    for (let y = cursor + step; Math.abs(y - cursor) <= MOST_ROWS; y += step) {
      const line = y < buffer.baseY ? undefined : buffer.getLine(y);
      if (!line) return undefined;
      if (isEdge(line, start)) return y;
    }
    return undefined;
  };
  const [above, below] = [edge(-1), edge(1)];
  if (above === undefined || below === undefined) return undefined;
  const lines: IBufferLine[] = [];
  for (let y = above + 1; y < below; y++) {
    const line = buffer.getLine(y);
    if (line) lines.push(line);
  }
  return { lines, onFirst: cursor === above + 1 };
}

/** What stands in Antigravity's input, "" when it is empty; `undefined` when the cursor is not in it, as in a menu, a question or the list of chats. */
export function agyInput(buffer: IBuffer): string | undefined {
  const under = buffer.getLine(buffer.baseY + buffer.cursorY);
  if (!under) return undefined;
  for (const start of paneStarts(under, buffer.cursorX)) {
    const box = boxAround(buffer, start);
    if (!box) continue;
    const { lines, onFirst } = box;
    const rows = lines.map((line) =>
      line.translateToString(false, start).trimEnd(),
    );
    if (!/^>( |$)/.test(rows[0] ?? "")) return undefined;
    const first = start + 2;
    const hint = lines.map((line, at) => colour(line, at ? start : first));
    // A hint wraps in a narrow pane; an empty second row is a draft of line breaks.
    const empty =
      hint.length === 1
        ? hint[0] !== "other"
        : hint.every((row) => row === "grey");
    if (onFirst && buffer.cursorX === first && empty) return "";
    // Spaces and line breaks alone are a draft too.
    return rows.map((row) => row.slice(2)).join("\n") || " ";
  }
  return undefined;
}

/** Without the breaks a narrow pane puts in. */
export const bare = (text: string) => text.replace(/\s/g, "");
// Antigravity's list of folders adds one to the folder picked in it.
const withoutSlash = (text: string) => bare(text).replace(/[\\/]+$/, "");

/** Whether the input is a draft of spaces or line breaks alone, which `agyInput` tells from an empty one. */
export function isBlankDraft(input: string | undefined): boolean {
  return input !== undefined && input !== "" && bare(input) === "";
}

/** Whether the input holds exactly `typed`, whatever rows it is wrapped into, or the same folder with a slash after it. */
export function holdsOnly(input: string | undefined, typed: string): boolean {
  return input !== undefined && withoutSlash(input) === withoutSlash(typed);
}

/** Whether `typed` stands somewhere in the input. */
export function holds(input: string | undefined, typed: string): boolean {
  return input !== undefined && bare(input).includes(bare(typed));
}
