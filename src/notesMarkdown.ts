/** A piece of a line; `bold` may hold the others. */
export type Inline =
  | { kind: "text"; text: string }
  | { kind: "code"; text: string }
  | { kind: "link"; text: string; href: string }
  | { kind: "bold"; inlines: Inline[] };

export interface ListItem {
  depth: number;
  inlines: Inline[];
}

export type Block =
  | { kind: "heading"; inlines: Inline[] }
  | { kind: "paragraph"; inlines: Inline[] }
  | { kind: "list"; ordered: boolean; items: ListItem[] }
  | { kind: "code"; text: string };

// Code first, so markers inside it stay as written.
const INLINE =
  /`(?<code>[^`]+)`|\*\*(?<bold>.+?)\*\*|\[(?<label>[^\]]+)\]\((?<target>(?:[^\s()]|\([^\s()]*\))+)\)|(?<bare>https?:\/\/[^\s<>)]*[^\s<>).,;:!?'"*])/g;

function isWebLink(href: string): boolean {
  return /^https?:\/\//i.test(href) && URL.canParse(href);
}

function parseInlines(line: string): Inline[] {
  const found: Inline[] = [];
  const text = (value: string) => {
    if (value !== "") found.push({ kind: "text", text: value });
  };
  let at = 0;
  for (const match of line.matchAll(INLINE)) {
    text(line.slice(at, match.index));
    at = match.index + match[0].length;
    const { code, bold, label, target, bare } = match.groups ?? {};
    if (code !== undefined) found.push({ kind: "code", text: code });
    else if (bold !== undefined)
      found.push({ kind: "bold", inlines: parseInlines(bold) });
    else if (label !== undefined && target !== undefined) {
      if (isWebLink(target))
        found.push({ kind: "link", text: label, href: target });
      else text(label);
    } else if (bare !== undefined)
      found.push({ kind: "link", text: bare, href: bare });
  }
  text(line.slice(at));
  return found;
}

type Draft =
  | { kind: "paragraph"; lines: string[] }
  | {
      kind: "list";
      ordered: boolean;
      items: { indent: number; lines: string[] }[];
    };

function finished(draft: Draft): Block {
  if (draft.kind === "paragraph")
    return { kind: "paragraph", inlines: parseInlines(draft.lines.join(" ")) };
  return {
    kind: "list",
    ordered: draft.ordered,
    items: draft.items.map((item) => ({
      depth: Math.min(Math.floor(item.indent / 2), 3),
      inlines: parseInlines(item.lines.join(" ")),
    })),
  };
}

/** `line` with its comments dropped, code spans kept whole, and whether a comment is still open at its end. */
function withoutComments(line: string, inComment: boolean): [string, boolean] {
  let rest = line;
  if (inComment) {
    const end = rest.indexOf("-->");
    if (end < 0) return ["", true];
    rest = rest.slice(end + 3);
  }
  let open = false;
  const kept = rest.replace(/`[^`]+`|<!--.*?(-->|$)/g, (found, end) => {
    if (found.startsWith("`")) return found;
    open = end !== "-->";
    return "";
  });
  return [kept, open];
}

/** The Markdown release notes use: headings, lists, paragraphs, code, bold and web links; anything else stays text. */
export function parseNotes(markdown: string): Block[] {
  const blocks: Block[] = [];
  let draft: Draft | undefined;
  let code: { fence: string; lines: string[] } | undefined;
  let inComment = false;
  const flush = () => {
    if (draft) blocks.push(finished(draft));
    draft = undefined;
  };
  for (const raw of markdown.split(/\r?\n/)) {
    if (code) {
      const closing = /^\s*(`{3,})\s*$/.exec(raw)?.[1];
      if (closing !== undefined && closing.length >= code.fence.length) {
        blocks.push({ kind: "code", text: code.lines.join("\n") });
        code = undefined;
      } else code.lines.push(raw);
      continue;
    }
    const [line, commentOpen] = withoutComments(raw, inComment);
    inComment = commentOpen;
    if (line.trim() === "" && raw.trim() !== "") continue;
    const fence = /^\s*(`{3,})[^`]*$/.exec(line)?.[1];
    if (fence !== undefined) {
      flush();
      code = { fence, lines: [] };
      continue;
    }
    const heading = /^#{1,6}\s+(.+?)\s*#*$/.exec(line)?.[1];
    if (heading !== undefined) {
      flush();
      blocks.push({ kind: "heading", inlines: parseInlines(heading) });
      continue;
    }
    if (line.trim() === "") {
      flush();
      continue;
    }
    const item = /^(\s*)(?:[*+-]|(\d+)[.)])\s+(.+)$/.exec(line);
    if (item) {
      const ordered = item[2] !== undefined;
      const row = { indent: item[1]?.length ?? 0, lines: [item[3] ?? ""] };
      if (
        draft?.kind === "list" &&
        (row.indent > 0 || draft.ordered === ordered)
      )
        draft.items.push(row);
      else {
        flush();
        draft = { kind: "list", ordered, items: [row] };
      }
      continue;
    }
    if (!draft) draft = { kind: "paragraph", lines: [] };
    const open = draft.kind === "list" ? draft.items.at(-1) : draft;
    open?.lines.push(line.trim());
  }
  flush();
  if (code) blocks.push({ kind: "code", text: code.lines.join("\n") });
  return blocks;
}
