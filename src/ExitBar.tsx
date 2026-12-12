import { Show } from "solid-js";

/** Antigravity CLI resumes the folder's newest chat with this, as its own help documents. */
export const AGY_CONTINUE = "--continue";

/** Over a tab whose program exited or lost its connection: start it again in the same pane, which keeps what it showed. */
export function ExitBar(props: {
  label: string;
  /** The program's output stopped while it still ran; starting again ends it first. */
  lost?: boolean;
  /** Antigravity CLI can also pick up its last chat in the folder. */
  canContinue: boolean;
  onStart: (args: string[]) => void;
}) {
  return (
    <div class="sign-in-bar exit-bar">
      <span>
        {props.lost
          ? `Lost connection to ${props.label}.`
          : `${props.label} exited.`}
      </span>
      <span class="exit-actions">
        <Show when={props.canContinue}>
          <button
            type="button"
            onClick={() => {
              props.onStart([AGY_CONTINUE]);
            }}
          >
            Continue last chat
          </button>
        </Show>
        <button
          type="button"
          class="go"
          onClick={() => {
            props.onStart([]);
          }}
        >
          {props.lost ? "Restart" : "Start again"}
        </button>
      </span>
    </div>
  );
}
