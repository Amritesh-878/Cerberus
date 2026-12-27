import { type JSX, splitProps } from "solid-js";

type Native = JSX.ButtonHTMLAttributes<HTMLButtonElement>;

export type ButtonKind = "primary" | "secondary" | "quiet" | "danger";

/** The words of a class attribute, with the missing ones left out. */
export function classes(...names: (string | false | undefined)[]): string {
  return names.filter(Boolean).join(" ");
}

/** Every button with words on it. `aria-pressed` makes it a choice, which shows the picked one. */
export function Button(
  props: Native & {
    /** `primary` is the one main action, `quiet` has no box until pointed at, `danger` removes something. */
    kind?: ButtonKind;
    /** `small` for cards, bars and rows, `large` for a page's main action. */
    size?: "small" | "large";
  },
) {
  const [own, rest] = splitProps(props, ["kind", "size", "class"]);
  return (
    <button
      type="button"
      {...rest}
      class={classes("button", own.kind ?? "secondary", own.size, own.class)}
    />
  );
}

/** A button with only an icon; `label` is its name for a screen reader. */
export function IconButton(
  props: Omit<Native, "aria-label"> & {
    label: string;
    /** With a border, for a row's own buttons. */
    boxed?: boolean;
    size?: "small";
  },
) {
  const [own, rest] = splitProps(props, ["label", "boxed", "size", "class"]);
  return (
    <button
      type="button"
      {...rest}
      aria-label={own.label}
      class={classes("icon-button", own.boxed && "boxed", own.size, own.class)}
    />
  );
}
