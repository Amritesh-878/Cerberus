import { type JSX, Show, splitProps } from "solid-js";

/** One line of a menu: an icon, its words and a quiet hint at the end, such as its keys. */
export function MenuItem(
  props: JSX.ButtonHTMLAttributes<HTMLButtonElement> & {
    icon?: JSX.Element;
    hint?: string;
  },
) {
  const [own, rest] = splitProps(props, ["icon", "hint", "children"]);
  return (
    <button type="button" role="menuitem" {...rest} class="menu-item">
      {own.icon}
      <span class="menu-text">{own.children}</span>
      <Show when={own.hint}>
        <span class="menu-key">{own.hint}</span>
      </Show>
    </button>
  );
}

/** The line between two groups of a menu. */
export function MenuLine() {
  return <hr class="menu-sep" />;
}
