import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { onCleanup, onMount } from "solid-js";

import type { ChatInputs } from "./chatInput";
import type { Sender } from "./Terminal";
import type { TabId } from "./tree";

/** Holds back every `/add-dir` to a Claude tab from before the core types a message there until the user sends it, as its Enter would send the message; the core waits for the answer. */
export function answerCoreTypes(
  inputs: Pick<ChatInputs, "senders">,
  /** Nothing was typed after all, so what waited for the input can go. */
  released: (tab: TabId) => void,
) {
  const answer = async (id: number, sender: Sender | undefined) => {
    sender?.coreTypes();
    // One sent just before must be in the program first, or its Enter would come after the message.
    await sender?.written();
    await invoke("agy_looked", { id, found: "draft" });
  };
  onMount(() => {
    const listening = [
      listen<{ id: number; tab: number }>(
        "core-types",
        ({ payload: { id, tab } }) => {
          answer(id, inputs.senders.get(tab)).catch((error: unknown) => {
            console.error("could not let the core type a message:", error);
          });
        },
      ),
      listen<{ tab: number; typed: boolean }>(
        "core-typed",
        ({ payload: { tab, typed } }) => {
          inputs.senders.get(tab)?.coreTyped(typed);
          if (!typed) released(tab);
        },
      ),
    ];
    onCleanup(() => {
      for (const one of listening)
        void one.then((stop) => {
          stop();
        });
    });
  });
}
