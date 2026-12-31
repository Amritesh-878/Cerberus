import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { onCleanup, onMount } from "solid-js";

import type { ChatInputs } from "./chatInput";
import type { Sender } from "./Terminal";

/** Counts a Claude tab's input as filled before the core types a message there, so no `/add-dir` sends it with Enter; the core waits for the answer. */
export function answerCoreTypes(inputs: Pick<ChatInputs, "senders">) {
  const answer = async (id: number, sender: Sender | undefined) => {
    sender?.filled();
    // One sent just before must be in the program first, or its Enter would come after the message.
    await sender?.written();
    await invoke("agy_looked", { id, found: "draft" });
  };
  onMount(() => {
    const listening = listen<{ id: number; tab: number }>(
      "core-types",
      ({ payload: { id, tab } }) => {
        answer(id, inputs.senders.get(tab)).catch((error: unknown) => {
          console.error("could not let the core type a message:", error);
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
