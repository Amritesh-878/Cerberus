export interface KeyChord {
  key: string;
  /** The physical key, for chords whose `key` changes with Shift, such as `]`. */
  code?: string;
  /** Names the layout's Latin letter where `key` can't, as with Option held or on a Cyrillic layout. */
  keyCode?: number;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
  getModifierState?: (key: string) => boolean;
}

/** `other` is Windows; Linux takes its keys from Windows, so only fonts and the command link tell it apart. */
export type Platform = "mac" | "linux" | "other";

/** One set of keys. `name` is what the key prints, and `code` its place where a layout or Shift changes that. */
export interface Keys {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  name: string;
  code?: string;
}

// Shift turns `]` into `}` and `/` into `?` on a US layout, so these match by physical key.
const CODE_OF: Readonly<Partial<Record<string, string>>> = {
  "[": "BracketLeft",
  "]": "BracketRight",
  "/": "Slash",
};

// What each sign key types on a US layout, alone and with Shift.
const US_SIGNS: Readonly<Partial<Record<string, string>>> = {
  Backquote: "`~",
  Minus: "-_",
  Equal: "=+",
  BracketLeft: "[{",
  BracketRight: "]}",
  Backslash: "\\|",
  Semicolon: ";:",
  Quote: "'\"",
  Comma: ",<",
  Period: ".>",
  Slash: "/?",
};

const NAMED: ReadonlySet<string> = new Set([
  "Tab",
  "Enter",
  "Escape",
  "Backspace",
  "Delete",
  "Insert",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Space",
  ...Array.from({ length: 24 }, (_, i) => `F${String(i + 1)}`),
]);

const FUNCTION_KEY = /^F\d+$/;

export function isFunctionKey(name: string): boolean {
  return FUNCTION_KEY.test(name) && NAMED.has(name);
}

/** AltGr types characters, and on Windows it arrives as Ctrl+Alt. A Mac has none, and may report Option as it. */
export function altGr(chord: KeyChord, platform: Platform): boolean {
  return platform !== "mac" && chord.getModifierState?.("AltGraph") === true;
}

/** Windows types a character by its number with Alt held, such as Alt+0150. */
export function altCode(chord: KeyChord, platform: Platform): boolean {
  return (
    platform === "other" &&
    chord.altKey &&
    !chord.ctrlKey &&
    chord.code?.startsWith("Numpad") === true
  );
}

// Not for a letter whose capital is another key's, such as the Turkish dotless i.
function capital(key: string): string {
  const upper = key.toUpperCase();
  return upper.toLowerCase() === key.toLowerCase() ? upper : key;
}

/** The key by the name on it, the same with and without Shift; undefined for one that can't be told. */
export function keyName(
  chord: KeyChord,
  platform: Platform,
): Pick<Keys, "name" | "code"> | undefined {
  const { key, code = "" } = chord;
  if (key === " " || code === "Space") return { name: "Space" };
  if (NAMED.has(key)) return { name: key };
  // Option on a Mac makes another character, and a dead key none, so neither says which key it is.
  const hidden = key === "Dead" || (platform === "mac" && chord.altKey);
  if (!hidden && Array.from(key).length !== 1) return undefined;
  const digit = /^(?:Digit|Numpad)(\d)$/.exec(code)?.[1];
  if (digit !== undefined) return { name: digit };
  if (!hidden && /^[a-z]$/i.test(key)) return { name: key.toUpperCase() };
  const sign = US_SIGNS[code];
  if (hidden || (/\p{L}/u.test(key) && !/\p{Script=Latin}/u.test(key))) {
    const typed = chord.keyCode ?? 0;
    const name =
      typed >= 65 && typed <= 90
        ? String.fromCharCode(typed)
        : (/^Key([A-Z])$/.exec(code)?.[1] ?? sign?.[0]);
    return name === undefined ? undefined : { name };
  }
  if (sign?.includes(key)) return { name: sign.charAt(0) };
  return code === "" ? { name: capital(key) } : { name: capital(key), code };
}

/** Reads keys as they are saved and listed: `Ctrl+Shift+T`, or `Ctrl+Ü BracketLeft` where the place matters. */
export function parseKeys(text: string): Keys | undefined {
  const mods = new Set<string>();
  let rest = text;
  for (;;) {
    const mod = /^(Cmd|Ctrl|Alt|Option|Shift)\+(?=.)/.exec(rest)?.[1];
    if (mod === undefined) break;
    mods.add(mod);
    rest = rest.slice(mod.length + 1);
  }
  const [, key = "", code] = /^([^\s\p{C}]+)(?: (\w+))?$/u.exec(rest) ?? [];
  if (!NAMED.has(key) && Array.from(key).length !== 1) return undefined;
  const name = NAMED.has(key) ? key : capital(key);
  const place = code ?? CODE_OF[name];
  return {
    ctrl: mods.has("Ctrl"),
    alt: mods.has("Alt") || mods.has("Option"),
    shift: mods.has("Shift"),
    meta: mods.has("Cmd"),
    name,
    ...(place === undefined ? {} : { code: place }),
  };
}

/** The text `parseKeys` reads back. */
export function writeKeys(keys: Keys, platform: Platform): string {
  const mods = [
    keys.meta && "Cmd",
    keys.ctrl && "Ctrl",
    keys.alt && (platform === "mac" ? "Option" : "Alt"),
    keys.shift && "Shift",
  ].filter((mod) => mod !== false);
  const place =
    keys.code === undefined || keys.code === CODE_OF[keys.name]
      ? ""
      : ` ${keys.code}`;
  return [...mods, keys.name].join("+") + place;
}

/** Keys as a person reads them. */
export function shownKeys(text: string): string {
  return text.replace(/(?<=.) \w+$/, "").replace("Arrow", "");
}

function sameModifiers(a: Keys, b: Omit<Keys, "name">): boolean {
  return (
    a.ctrl === b.ctrl &&
    a.alt === b.alt &&
    a.shift === b.shift &&
    a.meta === b.meta
  );
}

export function sameKeys(a: Keys, b: Keys): boolean {
  return (
    sameModifiers(a, b) &&
    (a.name === b.name || (a.code !== undefined && a.code === b.code))
  );
}

/** Whether the press is these keys, by what it types or by the key's place. */
export function presses(
  chord: KeyChord,
  keys: Keys,
  platform: Platform,
): boolean {
  const held = {
    ctrl: chord.ctrlKey,
    alt: chord.altKey,
    shift: chord.shiftKey,
    meta: chord.metaKey,
  };
  if (!sameModifiers(keys, held)) return false;
  return (
    chord.key.toLowerCase() === keys.name.toLowerCase() ||
    (keys.code !== undefined && chord.code === keys.code) ||
    keyName(chord, platform)?.name === keys.name
  );
}
