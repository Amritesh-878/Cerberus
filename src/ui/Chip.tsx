import { type JSX, splitProps } from "solid-js";

import { classes } from "./Button";

/** A button smaller than `Button`, for a word or two inside a row. */
export function Chip(
  props: JSX.ButtonHTMLAttributes<HTMLButtonElement> & {
    /** `quiet` has no box until picked with `aria-pressed`, `part` is one of a joined row in `chip-parts`, `pill` is a filter to put on and take off, `key` shows a shortcut's keys. */
    kind?: "quiet" | "part" | "pill" | "key";
  },
) {
  const [own, rest] = splitProps(props, ["kind", "class"]);
  return (
    <button
      type="button"
      {...rest}
      class={classes("chip", own.kind, own.class)}
    />
  );
}
