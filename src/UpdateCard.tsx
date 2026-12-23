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
              disabled={props.updates.saving()}
              class="go"
              onClick={() => {
                card().yes.run();
              }}
            >
              {card().yes.label}
            </button>
            <Show when={card().no}>
              {(no) => (
                <button
                  type="button"
                  disabled={props.updates.saving()}
                  onClick={() => {
                    no().run();
                  }}
                >
                  {no().label}
                </button>
              )}
            </Show>
            <Show when={card().off}>
              {(off) => (
                <button
                  type="button"
                  disabled={props.updates.saving()}
                  class="quiet-button"
                  onClick={() => {
                    off().run();
                  }}
                >
                  {off().label}
                </button>
              )}
            </Show>
          </div>
        </div>
      )}
    </Show>
  );
}
