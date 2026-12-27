import { Show } from "solid-js";
import { Button } from "./ui/Button";

/** Antigravity CLI resumes the folder's newest chat with this, as its own help documents. */
export const AGY_CONTINUE = "--continue";

/** Over a tab whose program exited or lost its connection: start it again in the same pane, which keeps what it showed. */
export function ExitBar(props: {
  label: string;
  /** The program's output stopped while it still ran; starting again ends it first. */
  lost?: boolean;
  /** The program never started, so nothing exited. */
  unstarted?: boolean;
  /** Antigravity CLI can also pick up the folder's newest chat, for a tab with none of its own. */
  canContinue: boolean;
  /** The chat failed to resume twice in a row: why, and the way to a new chat instead. */
  failed?: string;
  onNewChat?: () => void;
  /** Find chat lists Claude Code's chats only, so an Antigravity tab names `agy`'s own way back. */
  agy?: boolean;
  onStart: (args: string[]) => void;
}) {
  return (
    <div class="sign-in-bar exit-bar">
      <span>
        {props.failed ??
          (props.lost
            ? `Lost connection to ${props.label}.`
            : props.unstarted
              ? `${props.label} didn't start.`
              : `${props.label} exited.`)}
      </span>
      <span class="exit-actions">
        <Show when={props.failed !== undefined && props.onNewChat}>
          {(onNewChat) => (
            <Button
              size="small"
              title={
                props.agy
                  ? "A new chat in this folder; type /resume in agy to go back to the old one"
                  : "A new chat in this folder and account; the old one stays on disk and in Find chat"
              }
              onClick={() => {
                onNewChat()();
              }}
            >
              New chat in this tab
            </Button>
          )}
        </Show>
        <Show when={props.canContinue}>
          <Button
            size="small"
            onClick={() => {
              props.onStart([AGY_CONTINUE]);
            }}
          >
            Continue last chat
          </Button>
        </Show>
        <Button
          kind="primary"
          size="small"
          onClick={() => {
            props.onStart([]);
          }}
        >
          {props.failed !== undefined
            ? "Try again"
            : props.lost
              ? "Restart"
              : "Start again"}
        </Button>
      </span>
    </div>
  );
}
