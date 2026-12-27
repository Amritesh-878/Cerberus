import { classes } from "./Button";

/** What a chat or task is doing: a ring while it works, a dot when it waits for you or has ended. */
export function StatusMark(props: {
  kind: "working" | "waiting" | "idle";
  /** Read out and shown on hover; left out where the words beside it say the same. */
  label?: string;
  class?: string;
}) {
  return (
    <span
      class={classes("mark", props.kind, props.class)}
      role={props.label === undefined ? undefined : "img"}
      aria-label={props.label}
      title={props.label}
    />
  );
}
