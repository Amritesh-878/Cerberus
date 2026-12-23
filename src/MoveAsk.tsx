import { Show } from "solid-js";

import { folderName, type TreeTab, shownTitle } from "./tree";

/** Asks before a tab moves to a project whose folder it, or a sub-tab it carries, doesn't run in; each keeps its own folder, and its chat with it. */
export function MoveAsk(props: {
  tab: TreeTab | undefined;
  project: string;
  /** The tab that runs outside the project's folder: the moved one or one of its sub-tabs. */
  stays: TreeTab;
  folder: string;
  onMove: () => void;
  onCancel: () => void;
}) {
  const reason = (tab: TreeTab) => {
    const chat = props.stays.launch.program === "claude";
    if (props.stays.id === tab.id)
      return chat ? "Its chat stays in " : "It still runs in ";
    return `${shownTitle(props.stays)} ${chat ? "keeps its chat in" : "still runs in"} `;
  };
  return (
    <Show when={props.tab}>
      {(tab) => (
        <div class="confirm" role="alert">
          <p>
            Move {shownTitle(tab())} to {props.project}? {reason(tab())}
            <span title={props.folder}>{folderName(props.folder)}</span>.
          </p>
          <div class="confirm-actions">
            <button
              type="button"
              class="go"
              onClick={() => {
                props.onMove();
              }}
            >
              Move
            </button>
            <button
              type="button"
              onClick={() => {
                props.onCancel();
              }}
            >
              Cancel
            </button>
          </div>
        </div>
      )}
    </Show>
  );
}
