import type { IBuffer, IBufferLine } from "@xterm/xterm";

/** A long path wraps over at most this many rows of a narrow pane. */
const MOST_ROWS = 20;
/** The palette's bright black, which Antigravity writes its hint in an empty input with. */
const GREY = 8;

/** The line above the input, and the one below it, which can end in how full the chat is. */
function isRule(text: string): boolean {
  return /^─{3}.*─$/.test(text.trim());
}

/** The first column of the pane that column `at` is in, as Antigravity's list of chats can stand to its left. */
function paneStart(line: IBufferLine, at: number): number {
  for (let x = at; x >= 0; x--) {
    if (line.getCell(x)?.getChars() === "│") return x + 2;
  }
  return 0;
}

function onlyGrey(line: IBufferLine, from: number): boolean {
  for (let x = from; x < line.length; x++) {
    const cell = line.getCell(x);
    if (!cell || cell.getChars().trim() === "") continue;
    if (!cell.isFgPalette() || cell.getFgColor() !== GREY) return false;
  }
  return true;
}

/** What stands in Antigravity's input, "" when it is empty; `undefined` when the cursor is not in it, as in a menu, a question or the list of chats. */
export function agyInput(buffer: IBuffer): string | undefined {
  const top = buffer.baseY;
  const cursor = top + buffer.cursorY;
  const under = buffer.getLine(cursor);
  if (!under) return undefined;
  const start = paneStart(under, buffer.cursorX);
  const text = (y: number) =>
    y < top
      ? undefined
      : buffer.getLine(y)?.translateToString(false, start).trimEnd();
  const edge = (step: 1 | -1) => {
    for (let y = cursor + step; Math.abs(y - cursor) <= MOST_ROWS; y += step) {
      const row = text(y);
      if (row === undefined) return undefined;
      if (isRule(row)) return y;
    }
    return undefined;
  };
  const [above, below] = [edge(-1), edge(1)];
  if (above === undefined || below === undefined) return undefined;
  const rows: string[] = [];
  for (let y = above + 1; y < below; y++) rows.push(text(y) ?? "");
  if (!/^>( |$)/.test(rows[0] ?? "")) return undefined;
  const held = rows.map((row) => row.slice(2)).join("\n");
  const first = start + 2;
  const atStart = cursor === above + 1 && buffer.cursorX === first;
  if (rows.length === 1 && atStart && onlyGrey(under, first)) return "";
  // Spaces and line breaks alone are a draft too.
  return held === "" ? " " : held;
}

/** Whether the input holds exactly `typed`, whatever rows it is wrapped into. */
export function holdsOnly(input: string | undefined, typed: string): boolean {
  const bare = (text: string) => text.replace(/\s/g, "");
  return input !== undefined && bare(input) === bare(typed);
}
