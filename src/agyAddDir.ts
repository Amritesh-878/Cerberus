import { claim, release } from "./agyClaims";
import { bare, holds, holdsOnly } from "./agyInput";
import type { ChatInputs } from "./chatInput";
import { addDirCommand } from "./environment";
import { asPaste } from "./keys";
import type { TabAlert } from "./tabsState";
import type { Sender } from "./Terminal";
import type { TabId } from "./tree";

const LOOK_MS = 1_000;
const STEP_MS = 50;
// Longer than a message takes to be reported as a running turn, so the idle state is not from before it.
const QUIET_MS = 2_000;
// Longer than an idle chat needs to show what was pasted, or to take it.
const SLOW_MS = 3_000;
// Esc right before Enter would be read as Alt+Enter, a new line.
const KEY_GAP_MS = 300;
// A redraw in parts can show the input without its text for a moment.
const GONE_STEPS = 3;
const MOST_TRIES = 2;

type Held = "working" | "asking" | "unknown" | "away" | "draft";

const WHY: Record<Held, string> = {
  working: "Gemini is still working. It goes into the chat after that.",
  asking: "Antigravity is asking you something. Answer it first.",
  unknown:
    "Cerberus doesn't know yet if the chat is idle. It goes in once it is, or at the next start.",
  away: "The chat's input isn't on screen. Go back to it first.",
  draft: "There's text in the chat's input. Send or clear it first.",
};

/** How a paste ended; `gone`: it left the input unsent, so it may be pasted again. */
type End = "added" | "cleared" | "unsure" | "gone";

const RESULT: Record<Exclude<End, "gone">, (folder: string) => string> = {
  added: (folder) => `Added ${folder} to the chat`,
  cleared: (folder) =>
    `${folder} isn't in the running chat. It's saved, so the next start has it.`,
  unsure: (folder) =>
    `Cerberus can't tell if ${folder} went into the chat. It's saved, so the next start has it.`,
};

interface Deps {
  inputs: ChatInputs;
  setAlert: (id: TabId, alert: TabAlert | undefined) => void;
  alertOf: (id: TabId) => TabAlert | undefined;
  /** The tab's start count: a restart passes saved folders as `--add-dir`, so nothing queued before it is typed. */
  runOf: (id: TabId) => number;
  isRunning: (id: TabId) => boolean;
  /** Whether the tab still has the folder; it can be removed again while it waits. */
  hasFolder: (id: TabId, folder: string) => boolean;
}

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** One queue's notes over its tab: what it waits for goes once that is over or dismissed, and another part's note is never touched. */
function createNotes(deps: Deps, id: TabId, latest: Map<TabId, TabAlert>) {
  let waits: TabAlert | undefined;
  const dismissed = new Set<string>();
  const show = (text: string) => {
    const alert = { text };
    latest.set(id, alert);
    deps.setAlert(id, alert);
    return alert;
  };
  /** Whether the place over the tab is free, or holds a note of these queues. */
  const free = () => {
    const now = deps.alertOf(id);
    if (now === undefined || now === latest.get(id)) return true;
    waits = undefined;
    return false;
  };
  return {
    waiting: (text: string | undefined) => {
      if (!free()) return;
      const now = deps.alertOf(id);
      if (waits && now === undefined) {
        dismissed.add(waits.text);
        waits = undefined;
      }
      if (text !== undefined && !dismissed.has(text)) {
        if (waits?.text !== text) waits = show(text);
        return;
      }
      if (waits && now === waits) deps.setAlert(id, undefined);
      waits = undefined;
    },
    result: (text: string) => {
      if (free()) show(text);
      waits = undefined;
    },
  };
}

type Notes = ReturnType<typeof createNotes>;

/** Folders added to a running Antigravity chat as `/add-dir`: Enter is pressed only while the tab is idle and its input, read off the screen, holds that command and nothing else. */
export function createAgyAddDirs(deps: Deps) {
  // By start: one from an earlier start is never added to.
  const queues = new Map<TabId, { run: number; folders: string[] }>();
  const latest = new Map<TabId, TabAlert>();
  let stopped = false;

  const held = (id: TabId, sender: Sender): Held | undefined => {
    const state = deps.inputs.lastState.get(id);
    if (state === undefined || state === "asking") return state ?? "unknown";
    if (state !== "idle") return "working";
    const input = sender.input();
    if (input === undefined) return "away";
    return input === "" ? undefined : "draft";
  };

  /** Types the command and follows it until it has left the input; `undefined` once the chat itself is gone. */
  const type = async (
    id: TabId,
    sender: Sender,
    folder: string,
    notes: Notes,
    here: () => boolean,
  ): Promise<End | undefined> => {
    const command = addDirCommand(folder);
    const began = Date.now();
    let seen: "never" | "whole" | "changed" = "never";
    let entered = sender.entered();
    let sent = false;
    let shown = "";
    let missing = 0;
    let asked = false;
    let escaped = false;
    let pressed = false;
    // When the input last came to hold the command, or got a key from here.
    let since = began;

    const ended = (input: string, touched: boolean): End | undefined => {
      if (seen === "changed") return pressed ? "cleared" : "gone";
      if (seen === "whole") {
        if (pressed) return "added";
        if (!touched) return "gone";
        return sent ? "added" : "cleared";
      }
      // Keys arrive in order, so what the user typed later shows that the paste was handled, but not how.
      const handled = touched && (input !== "" || asked);
      return handled ? "unsure" : undefined;
    };
    const note = (touched: boolean, slow: boolean): string | undefined => {
      if (!deps.hasFolder(id, folder)) {
        if (pressed || (seen === "never" && !slow)) return undefined;
        const clear =
          seen === "never"
            ? `If ${command} turns up in the chat's input, clear it.`
            : `Clear ${command} from the chat's input.`;
        return `${folder} was removed from this tab. ${clear}`;
      }
      const why = held(id, sender);
      if (why !== undefined && why !== "draft")
        return touched || slow ? `${folder} is saved. ${WHY[why]}` : undefined;
      if (pressed)
        return slow
          ? `Antigravity hasn't taken ${command} yet. ${folder} is saved in any case.`
          : undefined;
      if (seen === "changed") return `${folder} is saved. ${WHY.draft}`;
      if (seen === "whole" && touched)
        return `${command} is in the chat's input. Press Esc, then Enter to add it, or clear it.`;
      if (seen === "whole" || !slow) return undefined;
      return touched
        ? `Antigravity hasn't shown ${command} yet. If it turns up in the input, send or clear it. ${folder} is saved in any case.`
        : `Antigravity hasn't shown ${command} yet. It goes in once it does. ${folder} is saved in any case.`;
    };

    sender.keys(asPaste(command));
    while (here()) {
      const now = Date.now();
      const touched = sender.quiet() <= now - began;
      const input = sender.input();
      const whole = holdsOnly(input, command);
      const state = deps.inputs.lastState.get(id);
      const partly = !whole && holds(input, command);
      if (sender.entered() !== entered) {
        entered = sender.entered();
        // An Enter while a question is open answers that.
        sent = seen === "whole" && state !== "asking";
      }
      asked ||= state === "asking";
      if (whole && seen !== "whole") {
        seen = "whole";
        since = now;
      }
      if (partly) seen = "changed";
      if ((whole || partly) && bare(input ?? "") !== shown) {
        shown = bare(input ?? "");
        // An Enter that picked from the list of folders changed the input and sent nothing.
        sent = false;
      }
      missing = input === undefined || whole || partly ? 0 : missing + 1;
      if (input !== undefined && missing >= GONE_STEPS) {
        const end = ended(input, touched);
        if (end) return end;
      }
      const mine =
        whole && !touched && state === "idle" && deps.hasFolder(id, folder);
      if (mine && !pressed && now - since >= KEY_GAP_MS) {
        // Esc closes the list of folders, from which Enter would pick another one.
        sender.keys(escaped ? "\r" : "\x1b");
        pressed = escaped;
        escaped = true;
        since = now;
      }
      notes.waiting(note(touched, now - since >= SLOW_MS));
      await sleep(STEP_MS);
    }
    return undefined;
  };

  const work = async (id: TabId, run: number, folders: string[]) => {
    const notes = createNotes(deps, id, latest);
    const here = () => !stopped && deps.runOf(id) === run && deps.isRunning(id);
    let tries = 0;
    while (here()) {
      const folder = folders[0];
      if (folder === undefined) break;
      if (!deps.hasFolder(id, folder)) {
        folders.shift();
        notes.waiting(undefined);
        continue;
      }
      const sender = deps.inputs.senders.get(id);
      const why = sender ? held(id, sender) : "unknown";
      notes.waiting(why && `${folder} is saved. ${WHY[why]}`);
      if (!sender || why !== undefined || sender.quiet() < QUIET_MS) {
        await sleep(LOOK_MS);
        continue;
      }
      if (!claim(sender, "folder", Infinity)) {
        await sleep(LOOK_MS);
        continue;
      }
      const end = await type(id, sender, folder, notes, here).finally(() => {
        release(sender, "folder");
      });
      if (end === undefined) break;
      tries += 1;
      if (end === "gone" && tries < MOST_TRIES) continue;
      tries = 0;
      folders.shift();
      if (end !== "added" && !deps.hasFolder(id, folder))
        notes.waiting(undefined);
      else notes.result(RESULT[end === "gone" ? "cleared" : end](folder));
    }
    if (!stopped) notes.waiting(undefined);
    if (queues.get(id)?.folders === folders) queues.delete(id);
  };

  return {
    add: (id: TabId, folder: string) => {
      const run = deps.runOf(id);
      const now = queues.get(id);
      if (now?.run === run) {
        if (!now.folders.includes(folder)) now.folders.push(folder);
        return;
      }
      const folders = [folder];
      queues.set(id, { run, folders });
      void work(id, run, folders);
    },
    stop: () => {
      stopped = true;
    },
  };
}
