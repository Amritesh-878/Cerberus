import type { ChatInputs } from "./chatInput";
import { addDirCommand } from "./environment";
import type { TabId } from "./tree";

/** Folders added to a running chat, each sent as `/add-dir` (the one command sent with Enter) once it is idle and empty. */
export function createAddDirQueue(deps: {
  inputs: ChatInputs;
  setAlert: (id: TabId, alert: string | undefined) => void;
  /** The tab's start count: a restart passes saved folders as `--add-dir`, so nothing queued before it is typed. */
  runOf: (id: TabId) => number;
}) {
  // In the order added; one goes per idle report, so the next never lands on the chat while it handles the last.
  const addDirs = new Map<TabId, string[]>();
  const queuedIn = new Map<TabId, number>();
  // Tabs sent one since their last idle report, which may still describe the chat before it.
  const sentSinceIdle = new Set<TabId>();
  /** `idle`: the chat just reported idle, so what was sent before has been handled. */
  const send = (id: TabId, idle = false) => {
    if (idle) sentSinceIdle.delete(id);
    if (queuedIn.get(id) !== deps.runOf(id)) addDirs.delete(id);
    const [folder, ...rest] = addDirs.get(id) ?? [];
    const sender = deps.inputs.senders.get(id);
    if (
      folder === undefined ||
      !sender ||
      deps.inputs.lastState.get(id) !== "idle"
    )
      return;
    if (sentSinceIdle.has(id) || !sender.empty()) return;
    sentSinceIdle.add(id);
    if (rest.length > 0) addDirs.set(id, rest);
    else addDirs.delete(id);
    sender.send(addDirCommand(folder));
    deps.setAlert(id, `Added ${folder} to the chat`);
  };
  return {
    send,
    add: (id: TabId, folder: string) => {
      if (queuedIn.get(id) !== deps.runOf(id)) addDirs.delete(id);
      queuedIn.set(id, deps.runOf(id));
      const queued = addDirs.get(id) ?? [];
      if (!queued.includes(folder)) addDirs.set(id, [...queued, folder]);
      send(id);
    },
  };
}
