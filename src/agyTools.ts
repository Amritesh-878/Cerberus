import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { IBuffer } from "@xterm/xterm";
import { onCleanup, onMount } from "solid-js";

import { release } from "./agyClaims";
import { bare, holdsOnly } from "./agyInput";
import { type Found, find } from "./agyPrompt";
import type { ChatInputs } from "./chatInput";
import { asPaste } from "./keys";
import type { Sender } from "./Terminal";

const COMMAND = "/mcp";
const CLEAR = "\x7f".repeat(COMMAND.length);
const STEP_MS = 50;
/** An idle Antigravity shows what was pasted, or opens its list, well within this. */
const SHOWN_MS = 3_000;
const CLOSED_MS = 1_000;

/** The rows on screen, and which of them the cursor is in. */
export interface Screen {
  rows: string[];
  cursor: number;
}

export function screenOf(buffer: IBuffer, height: number): Screen {
  const rows: string[] = [];
  for (let y = 0; y < height; y++)
    rows.push(
      buffer
        .getLine(buffer.baseY + y)
        ?.translateToString(true)
        .trimEnd() ?? "",
    );
  return { rows, cursor: buffer.cursorY };
}

/** Whether Enter would pick `/mcp` from what Antigravity offers under its input; one that doesn't know it would send it to Gemini. */
export function offersMcp({ rows, cursor }: Screen): boolean {
  const picked = rows.slice(cursor + 1).find((row) => /^(.*│ )?> /.test(row));
  return picked !== undefined && /> \/mcp(\s{2}|$)/.test(picked);
}

/** Whether the list of MCP servers is open, by the keys it names, which even the smallest pane shows. */
export function listsServers({ rows }: Screen): boolean {
  const shown = bare(rows.join("")).toLowerCase();
  return shown.includes("enteractions") && shown.includes("escexit");
}

async function until(done: () => boolean, most: number): Promise<boolean> {
  for (let ms = 0; ms < most; ms += STEP_MS) {
    if (done()) return true;
    await new Promise((resolve) => setTimeout(resolve, STEP_MS));
  }
  return done();
}

/** Opens and closes the list of MCP servers in an idle, empty prompt, which makes Antigravity load them without a call of the model. "empty" once that is done or can't be, anything else when the prompt is not free. */
async function loadTools(
  sender: Sender,
  isIdle: () => boolean,
): Promise<Found> {
  if (!isIdle()) return "unsure";
  const found = find(sender, "tools", Infinity);
  if (found !== "empty") return found;
  const began = Date.now();
  const touched = () => sender.quiet() <= Date.now() - began;
  const alone = () => holdsOnly(sender.input(), COMMAND);
  try {
    sender.keys(asPaste(COMMAND));
    const offered = await until(
      () => touched() || (alone() && offersMcp(sender.screen())),
      SHOWN_MS,
    );
    // What the user types now belongs to them, with the command in front of it.
    if (touched() || !isIdle()) return "draft";
    if (!offered) {
      if (alone()) sender.keys(CLEAR);
      return "empty";
    }
    sender.keys("\r");
    const open = () =>
      sender.input() === undefined && listsServers(sender.screen());
    // At once, as the list swallows what the user types.
    if ((await until(open, SHOWN_MS)) && isIdle()) {
      sender.keys("\x1b");
      await until(() => sender.input() !== undefined, CLOSED_MS);
    }
    return "empty";
  } finally {
    release(sender, "tools");
  }
}

/** Loads Gemini's tools in the prompts of Antigravity tabs where the core asks for it. */
export function answerAgyLoads(
  inputs: Pick<ChatInputs, "senders" | "lastState">,
) {
  const answer = async (id: number, tab: number) => {
    const sender = inputs.senders.get(tab);
    const isIdle = () => inputs.lastState.get(tab) === "idle";
    const found = sender ? await loadTools(sender, isIdle) : "unsure";
    await invoke("agy_looked", { id, found });
  };
  onMount(() => {
    const listening = listen<{ id: number; tab: number }>(
      "agy-load",
      ({ payload: { id, tab } }) => {
        answer(id, tab).catch((error: unknown) => {
          console.error("could not have Gemini's tools loaded:", error);
        });
      },
    );
    onCleanup(() => {
      void listening.then((stop) => {
        stop();
      });
    });
  });
}
