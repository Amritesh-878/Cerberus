import type { JSX } from "solid-js";

import { ChevronIcon } from "../icons";
import { Button, classes } from "./Button";

/** Words with a chevron that show or hide what is under them. */
export function Fold(props: {
  open: boolean;
  onToggle: () => void;
  class?: string;
  title?: string;
  ref?: (el: HTMLButtonElement) => void;
  /** Shown after the chevron, such as a sum while it is closed. */
  after?: JSX.Element;
  children: JSX.Element;
}) {
  return (
    <Button
      kind="quiet"
      size="small"
      class={classes("fold", props.class)}
      title={props.title}
      aria-expanded={props.open}
      ref={(el) => props.ref?.(el)}
      onClick={() => {
        props.onToggle();
      }}
    >
      {props.children}
      <ChevronIcon />
      {props.after}
    </Button>
  );
}
