import { type JSX, onCleanup, onMount, Show, splitProps } from "solid-js";

import type { Anchor } from "../place";
import { useEscape, Popover } from "./Popover";

const ITEMS = '[role="menuitem"]:not(:disabled)';

/** Up, Down, Home and End walk the enabled items, wrapping at the ends as a native menu does. */
function moveFocus(menu: HTMLElement, key: string): boolean {
  const items = [...menu.querySelectorAll<HTMLElement>(ITEMS)];
  if (items.length === 0) return false;
  const at = items.findIndex((item) => item === document.activeElement);
  const next =
    key === "Home"
      ? 0
      : key === "End"
        ? items.length - 1
        : key === "ArrowDown"
          ? (at + 1) % items.length
          : key === "ArrowUp"
            ? (at - 1 + items.length) % items.length
            : -1;
  if (next < 0) return false;
  items[next]?.focus();
  return true;
}

/** Whether Tab goes to another button of a question the menu asks, such as from Remove to Cancel. */
function staysInQuestion(menu: HTMLElement, back: boolean): boolean {
  const question = menu.querySelector('[role="alertdialog"]');
  const buttons = [
    ...(question?.querySelectorAll("button:not(:disabled)") ?? []),
  ];
  const at = buttons.findIndex((button) => button === document.activeElement);
  return at >= 0 && buttons[at + (back ? -1 : 1)] !== undefined;
}

/** What a key does in every menu: the arrows, Home and End walk its lines. True for the Tab that leaves it, which closes it. */
function leavesMenu(menu: HTMLElement, event: KeyboardEvent): boolean {
  if (event.key === "Tab") return !staysInQuestion(menu, event.shiftKey);
  if (moveFocus(menu, event.key)) event.preventDefault();
  return false;
}

/** The menu holds the focus even with nothing to pick, so Escape and the arrows reach it. */
function focusFirst(menu: HTMLElement | undefined): void {
  (
    menu?.querySelector<HTMLButtonElement>("button:not(:disabled)") ?? menu
  )?.focus();
}

/** A menu over the window, beside the click or the button that opened it. */
export function Menu(props: {
  label: string;
  anchor: Anchor;
  class?: string;
  busy?: boolean;
  closeOnResize?: boolean;
  /** Closing gives the focus to a terminal, which Tab must not move on from. */
  focusStays?: boolean;
  onClose: () => void;
  children: JSX.Element;
}) {
  let box: HTMLDivElement | undefined;
  onMount(() => {
    focusFirst(box);
  });
  return (
    <Popover
      role="menu"
      label={props.label}
      anchor={props.anchor}
      class={props.class}
      busy={props.busy}
      closeOnResize={props.closeOnResize}
      onClose={() => {
        props.onClose();
      }}
      ref={(el) => {
        box = el;
      }}
      onKeyDown={(event) => {
        if (!box || !leavesMenu(box, event)) return;
        if (props.focusStays) event.preventDefault();
        props.onClose();
      }}
    >
      {props.children}
    </Popover>
  );
}

/** A menu under its row in the panel; a press outside it other than on the row's own ⋯ closes it too. */
export function RowMenu(props: { onClose: () => void; children: JSX.Element }) {
  let box: HTMLDivElement | undefined;
  useEscape(() => {
    props.onClose();
  });
  onMount(() => {
    const onDown = (event: PointerEvent) => {
      // The row's own ⋯ toggles the menu on its click, so its press is not an outside click.
      const trigger = box?.parentElement?.querySelector(
        '[aria-haspopup="menu"]',
      );
      if (
        box &&
        event.target instanceof Node &&
        !box.contains(event.target) &&
        !trigger?.contains(event.target)
      ) {
        props.onClose();
      }
    };
    document.addEventListener("pointerdown", onDown, true);
    onCleanup(() => {
      document.removeEventListener("pointerdown", onDown, true);
    });
    focusFirst(box);
  });
  return (
    <div
      class="row-menu"
      role="menu"
      tabIndex={-1}
      ref={(el) => {
        box = el;
      }}
      onKeyDown={(event) => {
        if (leavesMenu(event.currentTarget, event)) props.onClose();
      }}
    >
      {props.children}
    </div>
  );
}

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
