import type { LiveState } from "./board";
import type { Sender } from "./Terminal";
import type { TabId } from "./tree";

/** Each open pane's way to type into its program, and each chat's last reported state. */
export function createChatInputs() {
  const typers = new Map<TabId, (text: string) => void>();
  const droppers = new Map<TabId, (paths: readonly string[]) => void>();
  const senders = new Map<TabId, Sender>();
  const focusers = new Map<TabId, () => void>();
  // Each chat's last reported state, so text goes in now only to a chat that has drawn its input box.
  const lastState = new Map<TabId, LiveState["state"]>();
  return {
    typers,
    droppers,
    senders,
    focusers,
    lastState,
    /** Types a line of its own, under whatever the input may already hold; a spare line break in an empty one is harmless. */
    typeLine: (id: TabId, text: string) => {
      const held = senders.get(id)?.empty() === false;
      typers.get(id)?.(held ? `\n${text}` : text);
    },
    /** Keeps the pane's typer; the cleanup leaves one a restarted pane set since. */
    bindTyper: (id: TabId, type: (text: string) => void) => {
      typers.set(id, type);
      return () => {
        if (typers.get(id) === type) typers.delete(id);
      };
    },
    bindDropper: (id: TabId, drop: (paths: readonly string[]) => void) => {
      droppers.set(id, drop);
      return () => {
        if (droppers.get(id) === drop) droppers.delete(id);
      };
    },
    bindFocuser: (id: TabId, focus: () => void) => {
      focusers.set(id, focus);
      return () => {
        if (focusers.get(id) === focus) focusers.delete(id);
      };
    },
    bindSender: (id: TabId, sender: Sender) => {
      senders.set(id, sender);
      return () => {
        if (senders.get(id) === sender) senders.delete(id);
      };
    },
  };
}

export type ChatInputs = ReturnType<typeof createChatInputs>;
