import { type JSX, splitProps } from "solid-js";

import { classes } from "./Button";

/** A small line that explains what is above it. */
export function Note(
  props: JSX.HTMLAttributes<HTMLParagraphElement> & { faint?: boolean },
) {
  const [own, rest] = splitProps(props, ["faint", "class"]);
  return (
    <p {...rest} class={classes("note", own.faint && "faint", own.class)} />
  );
}

/** A dialog's field: its name above the one input, select or text box inside. */
export function Field(props: { label: string; children: JSX.Element }) {
  return (
    <label class="env-field">
      <span>{props.label}</span>
      {props.children}
    </label>
  );
}
