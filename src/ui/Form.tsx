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

/** An explaining line on a page such as Settings, in the page's own text size. */
export function Hint(props: JSX.HTMLAttributes<HTMLParagraphElement>) {
  const [own, rest] = splitProps(props, ["class"]);
  return <p {...rest} class={classes("hint", own.class)} />;
}

interface OnPage {
  /** On a page such as Settings, where the background is lighter than a dialog's field. */
  page?: boolean;
}

/** A field's name above the one input, select or text box inside. */
export function Field(
  props: OnPage & { label: string; children: JSX.Element },
) {
  return (
    <label class={classes("field", props.page && "on-page")}>
      <span>{props.label}</span>
      {props.children}
    </label>
  );
}

export function Input(
  props: JSX.InputHTMLAttributes<HTMLInputElement> & OnPage,
) {
  const [own, rest] = splitProps(props, ["page", "class"]);
  return (
    <input
      {...rest}
      class={classes("input", own.page && "on-page", own.class)}
    />
  );
}

export function Select(
  props: JSX.SelectHTMLAttributes<HTMLSelectElement> & OnPage,
) {
  const [own, rest] = splitProps(props, ["page", "class"]);
  return (
    <select
      {...rest}
      class={classes("input", own.page && "on-page", own.class)}
    />
  );
}

export function TextArea(
  props: JSX.TextareaHTMLAttributes<HTMLTextAreaElement>,
) {
  const [own, rest] = splitProps(props, ["class"]);
  return <textarea {...rest} class={classes("input", own.class)} />;
}
