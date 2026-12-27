import type { TabLive } from "./live";
import { setChatTitle, type TabId, type Tree } from "./tree";

/** The tree with each Claude tab titled as its chat is named now; an ended chat's shell, or live cards off, leaves the default. */
export function chatNamed(
  tree: Tree,
  live: readonly TabLive[],
  liveOn: boolean,
  ended: ReadonlySet<TabId>,
): Tree {
  let next = tree;
  for (const { id, launch, chatTitle } of tree.tabs) {
    if (launch.program !== "claude") continue;
    const shown = live.find((t) => t.tab === id);
    // Between a program's exit and its next start the core lists no tab, and a chat being moved keeps its name.
    const name = shown ? (shown.chatName ?? undefined) : chatTitle;
    next = setChatTitle(next, id, liveOn && !ended.has(id) ? name : undefined);
  }
  return next;
}
