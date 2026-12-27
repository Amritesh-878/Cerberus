import { type JSX, splitProps } from "solid-js";

import { classes } from "./Button";

/** A button smaller than `Button`, for a word or two inside a row. */
export function Chip(
  props: JSX.ButtonHTMLAttributes<HTMLButtonElement> & {
    /** `quiet` has no box until picked with `aria-pressed`, `key` shows a shortcut's keys. */
    kind?: "quiet" | "key";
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
