import { Show } from "solid-js";

import type { Updates } from "./updateState";
import { Button } from "./ui/Button";
import { Actions } from "./ui/Ask";

/** Update news that needs an answer, over whatever is on screen; it stays until answered and never takes the keyboard. */
export function UpdateCard(props: { updates: Updates }) {
  return (
    <Show when={props.updates.card()}>
      {(card) => (
        <div class="update-card" role="status">
          <strong>{card().title}</strong>
          <p>{card().text}</p>
          <Actions>
            <Button
              kind="primary"
              disabled={props.updates.saving()}
              onClick={() => {
                card().yes.run();
              }}
            >
              {card().yes.label}
            </Button>
            <Show when={card().no}>
              {(no) => (
                <Button
                  disabled={props.updates.saving()}
                  onClick={() => {
                    no().run();
                  }}
                >
                  {no().label}
                </Button>
              )}
            </Show>
            <Show when={card().off}>
              {(off) => (
                <Button
                  kind="quiet"
                  disabled={props.updates.saving()}
                  class="quiet-button"
                  onClick={() => {
                    off().run();
                  }}
                >
                  {off().label}
                </Button>
              )}
            </Show>
          </Actions>
        </div>
      )}
    </Show>
  );
}
