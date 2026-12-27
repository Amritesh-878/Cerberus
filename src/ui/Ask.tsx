import type { JSX } from "solid-js";

import { classes } from "./Button";

/** A row of buttons, which wraps when it is short of room. */
export function Actions(props: {
  /** At the right, as a dialog's answers are. */
  end?: boolean;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <div class={classes("actions", props.end && "end", props.class)}>
      {props.children}
    </div>
  );
}

/** A question inside a list, card or form: what it asks, then `Actions` with the answers. */
export function Ask(props: {
  role: "alert" | "alertdialog" | "group";
  label?: string;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <div
      class={classes("ask", props.class)}
      role={props.role}
      aria-label={props.label}
    >
      {props.children}
    </div>
  );
}
