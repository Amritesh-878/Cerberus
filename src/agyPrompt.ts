import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { IBuffer } from "@xterm/xterm";
import { onCleanup, onMount } from "solid-js";

import { claim, release, type Typist } from "./agyClaims";
import { bare, holdsOnly, paneStarts } from "./agyInput";
import type { ChatInputs } from "./chatInput";
import type { Sender } from "./Terminal";

// Shorter than a pause in which the user thinks, and long enough that a word is not cut in two.
const QUIET_MS = 2_000;
const SHOWN_MS = 3_000;
const STEP_MS = 50;
// The core types right after it hears of an empty prompt, and then asks whether the text shows.
const TYPES_MS = 5_000;
/** So much of a text's end is told from anything else on screen. */
const TAIL = 40;
/** A narrow pane shows that much on at most this many rows. */
const MOST_ROWS = 20;
/** What Antigravity shows in place of a long paste. */
const FOLDED = /\[Pasted text #\d+/;

/** What a look at the prompt finds, as the core knows it. */
export type Found = "empty" | "draft" | "away" | "unsure";

interface Look {
  id: number;
  tab: number;
  /** Text just typed there, to say whether it shows. */
  typed: string | null;
}

/** Whether `text` ends where the cursor stands, on however many rows of the cursor's pane. */
export function endsAtCursor(buffer: IBuffer, text: string): boolean {
  const under = buffer.getLine(buffer.baseY + buffer.cursorY);
  if (!under) return false;
  const tail = bare(text).slice(-TAIL);
  const starts = paneStarts(under, buffer.cursorX);
  return tail !== "" && starts.some((start) => endsIn(buffer, start, tail));
}

function endsIn(buffer: IBuffer, start: number, tail: string): boolean {
  const cursor = buffer.baseY + buffer.cursorY;
  let shown = "";
  for (let y = cursor; y >= 0 && cursor - y < MOST_ROWS; y--) {
    const end = y === cursor ? buffer.cursorX : undefined;
    const row = buffer.getLine(y)?.translateToString(true, start, end) ?? "";
    shown = bare(row) + shown;
    if (shown.length >= tail.length) break;
  }
  return shown.endsWith(tail);
}

/** An empty prompt is then kept for `by`, for `ms`. */
export function find(
  sender: Sender | undefined,
  by: Typist,
  ms: number,
): Found {
  if (!sender || sender.quiet() < QUIET_MS) return "unsure";
  const input = sender.input();
  if (input === undefined) return "away";
  if (input !== "") return "draft";
  return claim(sender, by, ms) ? "empty" : "unsure";
}

function stands(sender: Sender, typed: string): boolean {
  const input = sender.input();
  return (
    holdsOnly(input, typed) ||
    (input !== undefined && FOLDED.test(input)) ||
    sender.endsWith(typed)
  );
}

async function shows(sender: Sender | undefined, typed: string) {
  if (!sender) return false;
  claim(sender, "message", TYPES_MS);
  // Also when it isn't seen, as it can show late; a line of its own under an empty prompt does no harm.
  sender.filled();
  try {
    for (let ms = 0; ms < SHOWN_MS; ms += STEP_MS) {
      if (stands(sender, typed)) return true;
      await new Promise((resolve) => setTimeout(resolve, STEP_MS));
    }
    return false;
  } finally {
    release(sender, "message");
  }
}

async function answer(sender: Sender | undefined, { id, typed }: Look) {
  let found = find(sender, "message", TYPES_MS);
  if (typed !== null) found = (await shows(sender, typed)) ? "draft" : "unsure";
  await invoke("agy_looked", { id, found });
}

/** Answers the core's looks at the prompts of Antigravity tabs, before and after it types a message there. */
export function answerAgyLooks(inputs: Pick<ChatInputs, "senders">) {
  onMount(() => {
    const listening = listen<Look>("agy-look", ({ payload }) => {
      const sender = inputs.senders.get(payload.tab);
      answer(sender, payload).catch((error: unknown) => {
        console.error("could not answer a look at a prompt:", error);
      });
    });
    onCleanup(() => {
      void listening.then((stop) => {
        stop();
      });
    });
  });
}
