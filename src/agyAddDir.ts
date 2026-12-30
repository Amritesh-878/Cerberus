import { holdsOnly } from "./agyInput";
import type { ChatInputs } from "./chatInput";
import { addDirCommand } from "./environment";
import { asPaste } from "./keys";
import type { Sender } from "./Terminal";
import type { TabId } from "./tree";

const LOOK_MS = 1_000;
const STEP_MS = 50;
// Longer than a message takes to be reported as a running turn, so the idle state is not from before it.
const QUIET_MS = 2_000;
const SHOWN_MS = 3_000;
// Esc right before Enter would be read as Alt+Enter, a new line.
const KEY_GAP_MS = 300;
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

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Folders added to a running Antigravity chat as `/add-dir`: Enter is pressed only while the tab is idle and its input, read off the screen, holds that command and nothing else. */
export function createAgyAddDirs(deps: {
  inputs: ChatInputs;
  setAlert: (id: TabId, alert: string) => void;
  /** The tab's start count: a restart passes saved folders as `--add-dir`, so nothing queued before it is typed. */
  runOf: (id: TabId) => number;
  isRunning: (id: TabId) => boolean;
  /** Whether the tab still has the folder; it can be removed again while it waits. */
  hasFolder: (id: TabId, folder: string) => boolean;
}) {
  // By start: one from an earlier start is never added to.
  const waiting = new Map<TabId, { run: number; folders: string[] }>();
  let stopped = false;

  const held = (id: TabId, sender: Sender): Held | "typing" | undefined => {
    const state = deps.inputs.lastState.get(id);
    if (state === undefined || state === "asking") return state ?? "unknown";
    if (state !== "idle") return "working";
    if (sender.quiet() < QUIET_MS) return "typing";
    const input = sender.input();
    if (input === undefined) return "away";
    return input === "" ? undefined : "draft";
  };
  const until = async (is: () => boolean) => {
    for (let ms = 0; ms < SHOWN_MS && !stopped; ms += STEP_MS) {
      if (is()) return true;
      await wait(STEP_MS);
    }
    return false;
  };

  /** `undefined` once the user or the chat came in between, with no Enter pressed. */
  const type = async (
    id: TabId,
    sender: Sender,
    folder: string,
  ): Promise<boolean | undefined> => {
    const command = addDirCommand(folder);
    const began = Date.now();
    const alone = () =>
      !stopped &&
      deps.inputs.senders.get(id) === sender &&
      deps.inputs.lastState.get(id) === "idle" &&
      sender.quiet() > Date.now() - began;
    const ready = () => holdsOnly(sender.input(), command);
    sender.keys(asPaste(command));
    const shown = await until(() => ready() || !alone());
    if (!alone()) return undefined;
    if (!shown) return false;
    await wait(KEY_GAP_MS);
    if (!alone()) return undefined;
    // Closes the list of folders, from which Enter would pick another one.
    sender.keys("\x1b");
    await wait(KEY_GAP_MS);
    if (!alone()) return undefined;
    if (!ready()) return false;
    sender.keys("\r");
    return until(() => sender.input() === "");
  };

  const work = async (id: TabId, run: number, folders: string[]) => {
    const told = new Set<Held>();
    let tries = 0;
    for (;;) {
      const folder = folders[0];
      const here = deps.runOf(id) === run && deps.isRunning(id);
      if (folder === undefined || stopped || !here) break;
      if (!deps.hasFolder(id, folder)) {
        folders.shift();
        continue;
      }
      const sender = deps.inputs.senders.get(id);
      const why = sender ? held(id, sender) : "unknown";
      if (!sender || why !== undefined) {
        // Once each, or a long turn with many questions would keep saying it.
        if (why !== undefined && why !== "typing" && !told.has(why)) {
          told.add(why);
          deps.setAlert(id, `${folder} is saved. ${WHY[why]}`);
        }
        await wait(LOOK_MS);
        continue;
      }
      const added = await type(id, sender, folder);
      if (added === undefined) continue;
      tries += 1;
      if (!added && tries < MOST_TRIES) continue;
      tries = 0;
      folders.shift();
      deps.setAlert(
        id,
        added
          ? `Added ${folder} to the chat`
          : `Could not add ${folder} to the running chat. It's saved, so the next start has it.`,
      );
    }
    if (waiting.get(id)?.folders === folders) waiting.delete(id);
  };

  return {
    add: (id: TabId, folder: string) => {
      const run = deps.runOf(id);
      const now = waiting.get(id);
      if (now?.run === run) {
        if (!now.folders.includes(folder)) now.folders.push(folder);
        return;
      }
      const folders = [folder];
      waiting.set(id, { run, folders });
      void work(id, run, folders);
    },
    stop: () => {
      stopped = true;
    },
  };
}
