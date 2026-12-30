import {
  altCode,
  altGr,
  isFunctionKey,
  type KeyChord,
  keyName,
  type Keys,
  parseKeys,
  type Platform,
  presses,
  sameKeys,
  shownKeys,
  writeKeys,
} from "./chords";

export { type KeyChord, type Platform, shownKeys } from "./chords";

export interface PastedData {
  getData: (format: string) => string;
  items: ArrayLike<{ kind: string; type: string }>;
}

function isTextPaste(chord: KeyChord): boolean {
  if (chord.altKey || chord.metaKey) return false;
  const key = chord.key.toLowerCase();
  return (
    (chord.ctrlKey && key === "v") ||
    (chord.shiftKey && !chord.ctrlKey && key === "insert")
  );
}

export function platformOf(userAgent: string): Platform {
  if (/Macintosh|Mac OS X/.test(userAgent)) return "mac";
  return /Linux|X11/.test(userAgent) ? "linux" : "other";
}

export const PLATFORM: Platform = platformOf(navigator.userAgent);

/** On macOS Cmd keys belong to Cerberus and the menu; elsewhere text pastes go to the webview's paste event. */
export function terminalHandlesKey(
  chord: KeyChord,
  platform: Platform = PLATFORM,
): boolean {
  return platform === "mac" ? !chord.metaKey : !isTextPaste(chord);
}

/** Text Cerberus types for the user as one bracketed paste: line ends become `\n` and control characters go, so it can never press Enter. */
export function asPaste(text: string): string {
  const clean = text.replace(/\r\n?/g, "\n").replace(/[^\P{Cc}\n\t]/gu, "");
  return `\x1b[200~${clean}\x1b[201~`;
}

const PASTE_START = "\x1b[200~";
const PASTE_END = "\x1b[201~";

// What follows ESC in the terminal's own reports: focus in and out, cursor position, device attributes, SGR mouse.
const TERMINAL_REPORT = /^\[(?:I|O|\d+;\d+R|[?>][\d;]*c|<\d+;\d+;\d+[Mm])$/;

/** The terminal answering the program, which types nothing. */
export function isReport(data: string): boolean {
  return data.startsWith("\x1b") && TERMINAL_REPORT.test(data.slice(1));
}

// What follows ESC for left, right, Home and End, plain or with a modifier, and for a word left or right.
const CURSOR_MOVE = /^(?:(?:\[(?:1;\d+)?|O)[CDFH]|[bf])$/;
// Ctrl+A, B, E and F, a line editor's own keys for the same.
const CTRL_MOVES = ["\x01", "\x02", "\x05", "\x06"];

/** A key that moves the cursor within a line and changes none of its text. */
export function movesCursor(data: string): boolean {
  if (CTRL_MOVES.includes(data)) return true;
  return data.startsWith("\x1b") && CURSOR_MOVE.test(data.slice(1));
}

/** Whether a program's input line may hold text once `data` reaches it: only Enter surely empties it, and Ctrl+C anywhere but in Antigravity and Codex. */
export function holdsText(
  before: boolean,
  data: string,
  kind: TabKind = "claude",
): boolean {
  // A bracketed paste's line breaks are text, not Enter.
  if (data.startsWith(PASTE_START) && data.endsWith(PASTE_END)) {
    return before || data.length > PASTE_START.length + PASTE_END.length;
  }
  // `agy` keeps its input on the first Ctrl+C, which only asks for a second one to exit.
  if (kind === "cli" && data.endsWith("\x03")) return before;
  // Only a plain Enter or Ctrl+C at the end empties it; Alt+Enter ("\x1b\r") is a newline in Claude Code.
  for (const ending of ["\r", "\x03"]) {
    if (data.endsWith(ending) && !data.endsWith(`\x1b${ending}`)) return false;
  }
  // Any key may type something (Up recalls a prompt, Esc restores a queued one).
  return before || (data.length > 0 && !isReport(data));
}

/** Input to send in place of a paste, or `undefined` to let xterm paste the text. */
export function pasteInput(
  pasted: PastedData,
  imagePasteKey: string | null,
): string | undefined {
  if (imagePasteKey === null || pasted.getData("text/plain") !== "") {
    return undefined;
  }
  const hasImage = Array.from(pasted.items).some(
    (item) => item.kind === "file" && item.type.startsWith("image/"),
  );
  return hasImage ? imagePasteKey : undefined;
}

export type Shortcut =
  | "nextTab"
  | "previousTab"
  | "newTab"
  | "pickTab"
  | "closeTab"
  | "reopenTab"
  | "nextWaiting"
  | "panel"
  | "projectCards"
  | "sessionCards"
  | "findChat"
  | "sidebar"
  | "settings"
  | "shortcuts";

type Chords = readonly (readonly [Shortcut, string])[];

// Cerberus's own keys, chosen to miss Claude Code's (Ctrl+T, Ctrl+C, Ctrl+V, Alt+V, Shift+Tab) and WebView2's Ctrl+Shift+J.
const OTHER_CHORDS: Chords = [
  ["nextTab", "Ctrl+Tab"],
  ["previousTab", "Ctrl+Shift+Tab"],
  ["newTab", "Ctrl+Shift+T"],
  // Ctrl+N is the next line in shells and lists, so the picker takes it only with Shift.
  ["pickTab", "Ctrl+Shift+N"],
  ["nextWaiting", "Ctrl+Shift+A"],
  ["closeTab", "Ctrl+Shift+W"],
  // Ctrl+Shift+T is New tab here, and Ctrl+Z stays with the terminal.
  ["reopenTab", "Ctrl+Shift+Z"],
  // Ctrl+B is Claude Code's background-task key, so the panel takes it only with Shift.
  ["panel", "Ctrl+Shift+B"],
  // Claude Code has no use for these; shells take them as a repeat count.
  ["projectCards", "Alt+1"],
  ["sessionCards", "Alt+2"],
  // Ctrl+F stays with the terminal; the search takes it only with Shift.
  ["findChat", "Ctrl+Shift+F"],
  // Ctrl+E is the end of the line in Claude Code's input, so the sidebar takes it only with Shift.
  ["sidebar", "Ctrl+Shift+E"],
  // Terminals have no code for Ctrl+comma, so neither Claude Code nor a shell reads it.
  ["settings", "Ctrl+,"],
  // Ctrl+/ stays with the terminal, where editors and shells use it.
  ["shortcuts", "Ctrl+Shift+/"],
];

// xterm never encodes Cmd keys on macOS, so Terminal.app's keys take nothing from Claude Code.
const MAC_CHORDS: Chords = [
  ["nextTab", "Cmd+Shift+]"],
  ["previousTab", "Cmd+Shift+["],
  ["nextTab", "Ctrl+Tab"],
  ["previousTab", "Ctrl+Shift+Tab"],
  ["newTab", "Cmd+T"],
  ["pickTab", "Cmd+Shift+N"],
  ["nextWaiting", "Cmd+Shift+A"],
  ["closeTab", "Cmd+W"],
  ["reopenTab", "Cmd+Shift+T"],
  ["panel", "Cmd+Shift+B"],
  // Not Option alone, which types @ and | with these digits on Spanish and Nordic keyboards.
  ["projectCards", "Cmd+Option+1"],
  ["sessionCards", "Cmd+Option+2"],
  ["findChat", "Cmd+Shift+F"],
  ["sidebar", "Cmd+Shift+E"],
  ["settings", "Cmd+,"],
  ["shortcuts", "Cmd+/"],
];

function chordsFor(platform: Platform): Chords {
  return platform === "mac" ? MAC_CHORDS : OTHER_CHORDS;
}

/** Renames the sidebar row or project that has focus. */
export const RENAME_KEY = "F2";

export function matches(
  chord: KeyChord,
  keys: string,
  platform: Platform,
): boolean {
  const wanted = parseKeys(keys);
  return wanted !== undefined && presses(chord, wanted, platform);
}

const MOVE_UP = "Alt+ArrowUp";
const MOVE_DOWN = "Alt+ArrowDown";

/** Alt+Up or Alt+Down (Option on macOS) on a focused sidebar row or project moves it up or down. */
export function moveStep(
  chord: KeyChord,
  platform: Platform = PLATFORM,
): 1 | -1 | undefined {
  if (matches(chord, MOVE_UP, platform)) return -1;
  if (matches(chord, MOVE_DOWN, platform)) return 1;
  return undefined;
}

/** Alt+Left or Alt+Right (Option on macOS) on a focused card of the right panel takes it to the other tab. */
export function sideStep(
  chord: KeyChord,
  platform: Platform = PLATFORM,
): 1 | -1 | undefined {
  if (matches(chord, "Alt+ArrowLeft", platform)) return -1;
  if (matches(chord, "Alt+ArrowRight", platform)) return 1;
  return undefined;
}

/** Those keys and the ones of `moveStep`, as a menu names them. */
export function cardKeys(platform: Platform = PLATFORM) {
  const alt = platform === "mac" ? "Option" : "Alt";
  return {
    up: `${alt}+Up`,
    down: `${alt}+Down`,
    left: `${alt}+Left`,
    right: `${alt}+Right`,
  };
}

function moveKeys(platform: Platform): readonly string[] {
  const alt = platform === "mac" ? "Option" : "Alt";
  return [`${alt}+Up`, `${alt}+Down`];
}

/** What a key pressed in the terminal does in place of xterm's own encoding. */
export type TerminalAction =
  | { kind: "send"; bytes: string }
  | { kind: "clear" }
  | { kind: "selectAll" }
  | { kind: "copy" };

// Terminal.app's natural text editing, with the bytes Ghostty sends by default on macOS.
const MAC_TERMINAL_KEYS: readonly (readonly [
  string,
  TerminalAction,
  string,
])[] = [
  ["Cmd+ArrowLeft", { kind: "send", bytes: "\x01" }, "Start of line"],
  ["Cmd+ArrowRight", { kind: "send", bytes: "\x05" }, "End of line"],
  ["Cmd+Backspace", { kind: "send", bytes: "\x15" }, "Delete to start of line"],
  ["Option+ArrowLeft", { kind: "send", bytes: "\x1bb" }, "Word back"],
  ["Option+ArrowRight", { kind: "send", bytes: "\x1bf" }, "Word forward"],
  ["Option+Backspace", { kind: "send", bytes: "\x1b\x7f" }, "Delete word back"],
  ["Cmd+C", { kind: "copy" }, "Copy the selection"],
  ["Cmd+K", { kind: "clear" }, "Clear the screen"],
  ["Cmd+A", { kind: "selectAll" }, "Select all"],
];

/** Cmd+C as terminals with the kitty keyboard protocol send it: Claude Code copies its own selection on it, and never reads it as Ctrl+C or text. */
export const CLAUDE_COPY = "\x1b[99;9u";

/** `cli`: Antigravity CLI or Codex CLI. */
export type TabKind = "claude" | "cli" | "shell";

const NEWLINE_KEY = "Shift+Enter";
// Claude Code reads this CSI u form as a newline, while xterm's plain Enter would send the message.
const CLAUDE_NEWLINE: TerminalAction = { kind: "send", bytes: "\x1b[13;2u" };
// Antigravity CLI and Codex CLI both document Ctrl+J as a newline; their Shift+Enter depends on the terminal.
const CLI_NEWLINE: TerminalAction = { kind: "send", bytes: "\n" };

/** Shift+Enter makes a newline in Claude Code, Antigravity CLI and Codex CLI; otherwise only macOS remaps keys. */
export function terminalAction(
  chord: KeyChord,
  kind: TabKind,
  platform: Platform = PLATFORM,
): TerminalAction | undefined {
  if (kind === "claude" && matches(chord, NEWLINE_KEY, platform))
    return CLAUDE_NEWLINE;
  if (kind === "cli" && matches(chord, NEWLINE_KEY, platform))
    return CLI_NEWLINE;
  if (platform !== "mac") return undefined;
  return MAC_TERMINAL_KEYS.find(([keys]) =>
    matches(chord, keys, platform),
  )?.[1];
}

/** Redo in a text field, which stays that there whatever else the keys do. */
export function isRedoKey(
  chord: KeyChord,
  platform: Platform = PLATFORM,
): boolean {
  return platform !== "mac" && matches(chord, "Ctrl+Shift+Z", platform);
}

/** Keys that would reload the page, which ends every tab's program. */
export function isReloadKey(
  chord: KeyChord,
  platform: Platform = PLATFORM,
): boolean {
  if (chord.key === "F5") return true;
  const key = chord.key.toLowerCase();
  const command = platform === "mac" ? chord.metaKey : chord.ctrlKey;
  const other = platform === "mac" ? chord.ctrlKey : chord.metaKey;
  return key === "r" && command && !other && !chord.altKey;
}

/** One action's keys. An action with two sets has two of these, told apart by `slot`. */
export interface Binding {
  shortcut: Shortcut;
  slot: number;
  /** Empty when the action has none. */
  keys: string;
  usual: string;
}

/** The changed shortcuts as saved: by action, one entry per slot, `null` for the default and "" for no keys. */
export type SavedShortcuts = Readonly<
  Partial<Record<string, readonly (string | null)[]>>
>;

const PC_KEYS: readonly (readonly [string, string])[] = [
  ["Ctrl+Shift+C", "copies"],
  ["Ctrl+Insert", "copies"],
  ["Ctrl+Shift+V", "pastes"],
  ["Shift+Insert", "pastes"],
  ["Alt+F4", "closes the window"],
  ["Alt+Space", "opens the window's menu"],
  ["Alt+Tab", "switches windows"],
];

// Told in the words of the refusal: "Ctrl+Shift+C copies."
const SYSTEM_KEYS: Readonly<
  Record<Platform, readonly (readonly [string, string])[]>
> = {
  other: [...PC_KEYS, ["Alt+V", "pastes an image into Claude Code"]],
  linux: PC_KEYS,
  mac: [
    ["Cmd+V", "pastes"],
    ["Cmd+X", "cuts"],
    ["Cmd+Z", "undoes"],
    ["Cmd+Shift+Z", "redoes"],
    ["Cmd+Q", "quits Cerberus"],
    ["Cmd+H", "hides Cerberus"],
    ["Cmd+Option+H", "hides the other apps"],
    ["Cmd+M", "minimizes the window"],
    ["Cmd+`", "switches windows"],
    ["Cmd+Tab", "switches apps"],
    ["Cmd+Space", "opens the system's search"],
  ],
};

const PROGRAM_KEYS: readonly string[] = [
  "Ctrl+C",
  "Ctrl+D",
  "Ctrl+Z",
  "Ctrl+V",
  "Ctrl+T",
  "Ctrl+B",
  "Ctrl+R",
  "Shift+Tab",
];

function fixedKeys(platform: Platform): readonly (readonly [string, string])[] {
  return [
    [RENAME_KEY, "renames"],
    [MOVE_UP, "moves a row up"],
    [MOVE_DOWN, "moves a row down"],
    [NEWLINE_KEY, "makes a new line in a message"],
    ...(platform === "mac"
      ? MAC_TERMINAL_KEYS.map(
          ([keys, , does]) => [keys, `is fixed: ${does}`] as const,
        )
      : []),
  ];
}

/** Why no action may have these keys, in one line; undefined when one may. */
export function refusal(keys: Keys, platform: Platform): string | undefined {
  const mac = platform === "mac";
  if (keys.meta && !mac) {
    return "Keys with the Windows or Super key belong to the system.";
  }
  const shown = shownKeys(writeKeys(keys, platform));
  const listed = (text: string) => {
    const other = parseKeys(text);
    return other !== undefined && sameKeys(keys, other);
  };
  const taken = [...fixedKeys(platform), ...SYSTEM_KEYS[platform]].find(
    ([text]) => listed(text),
  );
  if (taken) return `${shown} ${taken[1]}.`;
  if (
    PROGRAM_KEYS.some(listed) ||
    keys.name === "Enter" ||
    keys.name === "Escape"
  ) {
    return `Claude Code and shells need ${shown}.`;
  }
  const pressed = {
    key: keys.name,
    ctrlKey: keys.ctrl,
    altKey: keys.alt,
    shiftKey: keys.shift,
    metaKey: keys.meta,
  };
  if (isReloadKey(pressed, platform)) {
    return `${shown} would reload the window.`;
  }
  if (keys.ctrl || keys.alt || keys.meta || isFunctionKey(keys.name)) {
    return undefined;
  }
  return mac
    ? "Add Cmd, Ctrl or Option. Keys without one are for typing."
    : "Add Ctrl or Alt. Keys without one are for typing.";
}

// Terminals have no code for Ctrl with these.
const NO_CTRL_CODE = /^[,.;'=0129-]$/;

/** Whether a program in a terminal would otherwise get these keys. */
export function takenFromTerminal(keys: Keys): boolean {
  if (keys.meta) return false;
  if (keys.alt || isFunctionKey(keys.name)) return true;
  return keys.ctrl && !keys.shift && !NO_CTRL_CODE.test(keys.name);
}

export type Recorded =
  | { kind: "waiting" }
  | { kind: "refused"; why: string }
  | { kind: "keys"; keys: string; fromTerminal: boolean };

const MODIFIERS: ReadonlySet<string> = new Set([
  "Control",
  "Shift",
  "Alt",
  "AltGraph",
  "Meta",
  "OS",
  "Super",
  "Hyper",
  "Fn",
  "CapsLock",
  "NumLock",
  "ScrollLock",
]);

/** What a press means to a row waiting for keys. */
export function recordKeys(
  chord: KeyChord,
  platform: Platform = PLATFORM,
): Recorded {
  if (MODIFIERS.has(chord.key)) return { kind: "waiting" };
  if (altGr(chord, platform)) {
    return { kind: "refused", why: "AltGr is for typing characters." };
  }
  if (altCode(chord, platform)) {
    const why = "Alt with the number pad is for typing characters.";
    return { kind: "refused", why };
  }
  const key = keyName(chord, platform);
  if (!key) return { kind: "refused", why: "Cerberus can't read that key." };
  const keys: Keys = {
    ctrl: chord.ctrlKey,
    alt: chord.altKey,
    shift: chord.shiftKey,
    meta: chord.metaKey,
    ...key,
  };
  const why = refusal(keys, platform);
  if (why !== undefined) return { kind: "refused", why };
  return {
    kind: "keys",
    keys: writeKeys(keys, platform),
    fromTerminal: takenFromTerminal(keys),
  };
}

/** Every action's keys now. A saved entry that can't be used counts as unchanged, and a default yields to keys the user gave to something else. */
export function bindingsFor(
  saved: SavedShortcuts = {},
  platform: Platform = PLATFORM,
): readonly Binding[] {
  const slots = chordsFor(platform).map(([shortcut, usual], i, all) => ({
    shortcut,
    usual,
    slot: all.slice(0, i).filter(([s]) => s === shortcut).length,
  }));
  const taken: Keys[] = [];
  const chosen = slots.map(({ shortcut, slot }) => {
    const text = saved[shortcut]?.[slot];
    if (text === "") return "";
    const keys = parseKeys(text ?? "");
    if (!keys || refusal(keys, platform) !== undefined) return undefined;
    if (taken.some((other) => sameKeys(other, keys))) return undefined;
    taken.push(keys);
    return writeKeys(keys, platform);
  });
  return slots.map((slot, i) => {
    const usual = parseKeys(slot.usual);
    const free = !usual || !taken.some((other) => sameKeys(other, usual));
    return { ...slot, keys: chosen[i] ?? (free ? slot.usual : "") };
  });
}

/** What to save for these bindings: only the changes, and entries for actions this version doesn't know as they were. */
export function savedFrom(
  bindings: readonly Binding[],
  before: SavedShortcuts = {},
): SavedShortcuts {
  const known = new Set<string>(bindings.map((b) => b.shortcut));
  const saved: Record<string, readonly (string | null)[] | undefined> =
    Object.fromEntries(
      Object.entries(before).filter(([action]) => !known.has(action)),
    );
  for (const { shortcut } of bindings.filter((b) => b.keys !== b.usual)) {
    saved[shortcut] = bindings
      .filter((b) => b.shortcut === shortcut)
      .map((b) => (b.keys === b.usual ? null : b.keys));
  }
  return saved;
}

/** Gives a slot its keys and takes the same ones from `losers`, which are left without. */
export function rebind(
  bindings: readonly Binding[],
  target: Pick<Binding, "shortcut" | "slot">,
  keys: string,
  losers: readonly Binding[] = [],
): readonly Binding[] {
  const is = (a: Binding, b: Pick<Binding, "shortcut" | "slot">) =>
    a.shortcut === b.shortcut && a.slot === b.slot;
  return bindings.map((b) =>
    is(b, target)
      ? { ...b, keys }
      : losers.some((loser) => is(b, loser))
        ? { ...b, keys: "" }
        : b,
  );
}

/** Who has these keys already, `press` included, since one press can type one action's key at another's place. */
export function holders(
  bindings: readonly Binding[],
  keys: string,
  platform: Platform = PLATFORM,
  press?: KeyChord,
): readonly Binding[] {
  const wanted = parseKeys(keys);
  return bindings.filter((b) => {
    const theirs = parseKeys(b.keys);
    if (!theirs) return false;
    return (
      (wanted !== undefined && sameKeys(theirs, wanted)) ||
      (press !== undefined && presses(press, theirs, platform))
    );
  });
}

/** Keys the user chose win, where a layout lets one press be two actions' keys. */
export function shortcutFor(
  chord: KeyChord,
  platform: Platform = PLATFORM,
  bindings: readonly Binding[] = bindingsFor(undefined, platform),
): Shortcut | undefined {
  if (altGr(chord, platform) || altCode(chord, platform)) return undefined;
  const hits = bindings.filter((b) => matches(chord, b.keys, platform));
  return (hits.find((b) => b.keys !== b.usual) ?? hits[0])?.shortcut;
}

/** The keys to name for an action; empty when it has none. */
export function keysOf(
  shortcut: Shortcut,
  bindings: readonly Binding[],
): string {
  const first = bindings.find((b) => b.shortcut === shortcut && b.keys !== "");
  return shownKeys(first?.keys ?? "");
}

/** What the start page lists, built from the same keys `shortcutFor` answers to; an action without keys is left out. */
export function keyHelp(
  platform: Platform = PLATFORM,
  bindings: readonly Binding[] = bindingsFor(undefined, platform),
): readonly { keys: readonly string[]; does: string }[] {
  const row = (does: string, ...shortcuts: Shortcut[]) => ({
    keys: shortcuts.map((s) => keysOf(s, bindings)).filter((k) => k !== ""),
    does,
  });
  return [
    row("Switch tabs", "nextTab", "previousTab"),
    row("New tab", "newTab"),
    row("Next chat waiting on you", "nextWaiting"),
    { keys: [RENAME_KEY], does: "Rename" },
    row("Close tab", "closeTab"),
    row("Keyboard shortcuts", "shortcuts"),
  ].filter(({ keys }) => keys.length > 0);
}

export interface SheetSection {
  title: string;
  rows: readonly {
    does: string;
    keys: readonly string[];
    /** Set on a row whose keys can be changed. */
    shortcut?: Shortcut;
  }[];
}

const SHEET_ROWS: readonly (readonly [Shortcut, string])[] = [
  ["nextTab", "Next tab"],
  ["previousTab", "Previous tab"],
  ["newTab", "New tab"],
  ["pickTab", "New tab options"],
  ["closeTab", "Close tab"],
  ["reopenTab", "Reopen closed tab"],
  ["nextWaiting", "Next chat waiting on you"],
  ["panel", "Right panel"],
  ["projectCards", "Right panel: Project"],
  ["sessionCards", "Right panel: Session"],
  ["findChat", "Search tabs and chats"],
  ["sidebar", "Sidebar"],
  ["settings", "Settings"],
  ["shortcuts", "Keyboard shortcuts"],
];

/** Every key Cerberus answers to by default, alternates included, read from the tables the handlers use. */
export function shortcutSheet(
  platform: Platform = PLATFORM,
): readonly SheetSection[] {
  const chords = chordsFor(platform);
  const app: SheetSection = {
    title: "Tabs",
    rows: [
      ...SHEET_ROWS.map(([shortcut, does]) => ({
        does,
        shortcut,
        keys: chords.filter(([s]) => s === shortcut).map(([, keys]) => keys),
      })),
      {
        does: "Go to tab 1 to 9",
        keys: platform === "mac" ? ["Cmd+1", "Cmd+9"] : ["Ctrl+1", "Ctrl+9"],
      },
      { does: "Rename the focused tab or project", keys: [RENAME_KEY] },
      {
        does: "Move the focused tab, project or card",
        keys: moveKeys(platform),
      },
    ],
  };
  const claude: SheetSection = {
    title: "Claude Code",
    rows: [{ does: "New line in a message", keys: [NEWLINE_KEY] }],
  };
  if (platform !== "mac") return [app, claude];
  const terminal: SheetSection = {
    title: "Terminal",
    rows: MAC_TERMINAL_KEYS.map(([keys, , does]) => ({ does, keys: [keys] })),
  };
  return [app, claude, terminal];
}
