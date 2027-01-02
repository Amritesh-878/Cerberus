import { Terminal } from "@xterm/xterm";
import { createRoot } from "solid-js";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { claim } from "./agyClaims";
import { answerAgyLoads, listsServers, offersMcp, screenOf } from "./agyTools";
import type { LiveState } from "./board";
import type { Sender } from "./Terminal";

const core = vi.hoisted(() => ({
  load: undefined as ((event: { payload: unknown }) => void) | undefined,
  answers: [] as unknown[],
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (_: string, hear: (event: { payload: unknown }) => void) => {
    core.load = hear;
    return Promise.resolve(() => undefined);
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (_: string, args: unknown) => {
    core.answers.push(args);
    return Promise.resolve();
  },
}));

beforeEach(() => {
  vi.useFakeTimers();
  core.answers.length = 0;
});
afterEach(() => {
  vi.useRealTimers();
});

const TAB = 5;
const PASTE = "\x1b[200~/mcp\x1b[201~";
const CLEAR = "\x7f\x7f\x7f\x7f";
const RULE = "─".repeat(30);
const OFFER = ["> /mcp  Manage MCP servers", "  ↑/↓ navigate · enter select"];
const LIST = [
  "MCP Servers",
  ">  ✓ cerberus  Tools: send_to_tab",
  "Keyboard: ↑/↓ navigate  enter actions",
  "  esc exit",
];

/** An idle Antigravity as measured with 1.6.7. */
function agy() {
  const its = {
    input: "" as string | undefined,
    under: [] as string[],
    offer: OFFER,
    opens: true,
    deaf: false,
    state: "idle" as LiveState["state"],
    touchedAt: -Infinity,
  };
  const writes: string[] = [];
  const keys = (sent: string) => {
    writes.push(sent);
    if (its.deaf) return;
    if (sent === PASTE) [its.input, its.under] = ["/mcp", its.offer];
    else if (sent === CLEAR) [its.input, its.under] = ["", []];
    else if (sent === "\r" && its.opens)
      [its.input, its.under] = [undefined, LIST];
    else if (sent === "\r" || sent === "\x1b")
      [its.input, its.under] = ["", []];
  };
  const sender = {
    quiet: () => Date.now() - its.touchedAt,
    input: () => its.input,
    screen: () => ({
      rows: [RULE, `> ${its.input ?? ""}`, RULE, ...its.under],
      cursor: 1,
    }),
    keys,
  } as Sender;
  const load = async (ms = 8_000) => {
    const senders = new Map([[TAB, sender]]);
    const lastState = { get: () => its.state } as unknown as Map<
      number,
      LiveState["state"]
    >;
    await createRoot(async (dispose) => {
      answerAgyLoads({ senders, lastState });
      await vi.advanceTimersByTimeAsync(0);
      core.load?.({ payload: { id: 7, tab: TAB } });
      await vi.advanceTimersByTimeAsync(ms);
      dispose();
    });
    return core.answers;
  };
  return { its, writes, sender, load };
}

const found = (word: string) => [{ id: 7, found: word }];

test("the list is opened from an idle, empty prompt and closed at once", async () => {
  const tab = agy();
  expect(await tab.load(500)).toEqual(found("empty"));
  expect(tab.writes).toEqual([PASTE, "\r", "\x1b"]);
  expect(claim(tab.sender, "message", 1), "the prompt is free again").toBe(
    true,
  );
});

test.each<[string, (tab: ReturnType<typeof agy>) => void]>([
  ["draft", ({ its }) => (its.input = "half a thought")],
  ["away", ({ its }) => (its.input = undefined)],
  ["unsure", ({ its }) => (its.touchedAt = Date.now() - 500)],
  ["unsure", ({ its }) => (its.state = "working")],
  ["unsure", ({ its }) => (its.state = "asking")],
  ["unsure", ({ sender }) => claim(sender, "folder", Infinity)],
  ["unsure", ({ sender }) => claim(sender, "message", 9_000)],
  ["unsure", ({ sender }) => claim(sender, "tools", Infinity)],
])("nothing is typed into a prompt that is not free: %s", async (word, set) => {
  const tab = agy();
  set(tab);
  expect(await tab.load()).toEqual(found(word));
  expect(tab.writes).toEqual([]);
});

test.each([
  ["nothing", []],
  ["another command first", ["> /mcp-notes  My own", "  /mcp  Manage"]],
])(
  "Enter is not pressed when Antigravity offers %s, and the command is taken back",
  async (_, offer) => {
    const tab = agy();
    tab.its.offer = offer;
    expect(await tab.load()).toEqual(found("empty"));
    expect(tab.writes).toEqual([PASTE, CLEAR]);
  },
);

test("a command that never shows is neither sent nor taken back", async () => {
  const tab = agy();
  tab.its.deaf = true;
  expect(await tab.load()).toEqual(found("empty"));
  expect(tab.writes).toEqual([PASTE]);
});

test("a key of the user's or a turn that begins leaves the command alone", async () => {
  for (const change of ["key", "turn"]) {
    const tab = agy();
    core.answers.length = 0;
    tab.its.offer = [];
    const loading = tab.load();
    await vi.advanceTimersByTimeAsync(100);
    if (change === "key") tab.its.touchedAt = Date.now();
    else tab.its.state = "working";
    await vi.advanceTimersByTimeAsync(3_000);
    expect(await loading, change).toEqual(found("draft"));
    expect(tab.writes).toEqual([PASTE]);
  }
});

test("Esc is pressed only while the list stands there", async () => {
  const tab = agy();
  tab.its.opens = false;
  expect(await tab.load()).toEqual(found("empty"));
  expect(tab.writes).toEqual([PASTE, "\r"]);
});

/** What is read off a real terminal of this size. */
async function drawn(rows: string[], cols: number, cursor: number) {
  vi.useRealTimers();
  const term = new Terminal({
    cols,
    rows: rows.length + 2,
    allowProposedApi: true,
  });
  await new Promise<void>((done) => {
    term.write(`${rows.join("\r\n")}\x1b[${String(cursor + 1)};3H`, done);
  });
  const screen = screenOf(term.buffer.active, term.rows);
  term.dispose();
  return screen;
}

test("the offer is read under the input alone, also in a narrow pane and beside the list of chats", async () => {
  const offer = (row: string, before = "> hello") =>
    drawn([before, RULE, "> /mcp", RULE, row], 30, 2).then(offersMcp);
  expect(await offer("> /mcp  Manage MCP servers")).toBe(true);
  expect(await offer("> /mcp  Manage MCP se...")).toBe(true);
  expect(await offer("a chat │ > /mcp  Manage")).toBe(true);
  expect(await offer("> /mcp-notes  My own")).toBe(false);
  expect(await offer("", "> /mcp  what is it?")).toBe(false);
});

test("the list is known by its keys in every size and both spellings", async () => {
  const keys = (...rows: string[]) => drawn(rows, 30, 0).then(listsServers);
  expect(
    await keys(
      "Plugins",
      "Keyboard: ↑/↓ navigate",
      "  enter actions  esc exit",
    ),
  ).toBe(true);
  expect(
    await keys("MCP Servers", "↑/↓ Navigate", " enter Actions", " esc Exit"),
  ).toBe(true);
  expect(
    await keys("    [Restart]   Disable", "enter select  esc cancel"),
  ).toBe(false);
});
