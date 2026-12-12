import { Show } from "solid-js";

import { folderName, type TreeTab } from "./tree";

/** Asks before a tab moves to a project whose folder it doesn't run in; it keeps its own folder, and its chat with it. */
export function MoveAsk(props: {
  tab: TreeTab | undefined;
  project: string;
  folder: string;
  onMove: () => void;
  onCancel: () => void;
}) {
  return (
    <Show when={props.tab}>
      {(tab) => (
        <div class="confirm" role="alert">
          <p>
            Move {tab().title} to {props.project}?{" "}
            {tab().launch.program === "claude"
              ? "Its chat stays in "
              : "It still runs in "}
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
