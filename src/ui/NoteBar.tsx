import type { JSX } from "solid-js";

import { classes } from "./Button";

/** A line across the top of a pane: what it says at the left, its buttons (the children) at the right. */
export function NoteBar(props: {
  /** `alert` for news about a chat, `wait` for a tab that waits on you; plain without one. */
  tone?: "alert" | "wait";
  /** Read out when it appears; left out for a pane's own title. */
  role?: "alert" | "status";
  class?: string;
  icon?: JSX.Element;
  text: JSX.Element;
  /** Keeps the text on one line, for a name that may be long. */
  cut?: boolean;
  children: JSX.Element;
}) {
  return (
    <div class={classes("note-bar", props.tone, props.class)} role={props.role}>
      {props.icon}
      <span class="note-bar-text" classList={{ cut: props.cut === true }}>
        {props.text}
      </span>
      <span class="note-bar-actions">{props.children}</span>
    </div>
  );
}
