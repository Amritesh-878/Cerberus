import { getCurrentWebview } from "@tauri-apps/api/webview";
import { createSignal, onCleanup, onMount } from "solid-js";

import { dropPoint, paneAt } from "./fileDrop";
import { PLATFORM } from "./keys";
import type { TabId } from "./tree";

export interface DropTarget {
  /** Whether the tab's pane has a program to type into. */
  accepts: (tab: TabId) => boolean;
  drop: (tab: TabId, paths: string[]) => void;
}

/** Follows files dragged in from the OS: the pane under them while they hover, and their paths for that pane on drop. */
export function createFileDrop(target: DropTarget): () => TabId | undefined {
  const [over, setOver] = createSignal<TabId>();
  const paneUnder = (position: { x: number; y: number }) => {
    const point = dropPoint(position, PLATFORM, window.devicePixelRatio);
    const tab = paneAt(document.elementFromPoint(point.x, point.y));
    return tab !== undefined && target.accepts(tab) ? tab : undefined;
  };
  onMount(() => {
    // The core's window takes OS drops, so they never reach the page as drag events; tab drags use pointer events.
    const listening = getCurrentWebview()
      .onDragDropEvent(({ payload }) => {
        if (payload.type === "leave") {
          setOver(undefined);
          return;
        }
        const tab = paneUnder(payload.position);
        if (payload.type !== "drop") {
          setOver(tab);
          return;
        }
        setOver(undefined);
        if (tab !== undefined) target.drop(tab, payload.paths);
      })
      .catch((error: unknown) => {
        console.error("could not follow file drops:", error);
        return undefined;
      });
    onCleanup(() => {
      void listening.then((stop) => stop?.());
    });
  });
  return over;
}
