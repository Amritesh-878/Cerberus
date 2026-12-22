import { Show } from "solid-js";

import type { Updates } from "./updateState";

/** Update news that needs an answer, over whatever is on screen; it stays until answered and never takes the keyboard. */
export function UpdateCard(props: { updates: Updates }) {
  return (
    <Show when={props.updates.card()}>
      {(card) => (
        <div class="update-card" role="status">
          <strong>{card().title}</strong>
          <p>{card().text}</p>
          <div class="update-actions">
            <button
              type="button"
              class="go"
              onClick={() => {
                props.updates.review();
              }}
            >
              Review
            </button>
            <button
              type="button"
              onClick={() => {
                props.updates.later();
              }}
            >
              Later
            </button>
          </div>
        </div>
      )}
    </Show>
  );
}
