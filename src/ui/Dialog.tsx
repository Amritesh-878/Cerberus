import { type JSX, onCleanup, onMount, Show } from "solid-js";

import { backdropDismiss } from "../backdrop";
import { CloseIcon } from "../icons";
import { classes, IconButton } from "./Button";

/** The sheet's controls Tab can reach: enabled, and not inside a closed `<details>` other than its summary. */
function tabStops(sheet: HTMLElement): HTMLElement[] {
  return [
    ...sheet.querySelectorAll<HTMLElement>(
      "button, input, select, textarea, summary",
    ),
  ].filter(
    (el) =>
      !el.matches(":disabled") &&
      (el.tagName === "SUMMARY" || !el.closest("details:not([open])")),
  );
}

/** Wraps Tab and Shift+Tab inside the sheet, so focus never reaches the page behind a modal. */
export function keepInside(sheet: HTMLElement, event: KeyboardEvent): boolean {
  const stops = tabStops(sheet);
  const first = stops[0];
  const last = stops.at(-1);
  const active = document.activeElement;
  if (!first || !last) return true;
  const target =
    active === null || !sheet.contains(active)
      ? first
      : event.shiftKey && (active === first || active === sheet)
        ? last
        : !event.shiftKey && active === last
          ? first
          : undefined;
  target?.focus();
  return target !== undefined;
}

/** A modal over the window: its title, Tab kept inside, and the focus given back when it closes. */
export function Dialog(props: {
  /** Names the title for a screen reader, so it is unique on the page. */
  titleId: string;
  title: JSX.Element;
  /** It asks or tells something that can't wait. */
  alert?: boolean;
  describedBy?: string;
  class?: string;
  /** Escape, and a click outside; a form with unsaved edits asks here first. */
  onDismiss: (event?: KeyboardEvent) => void;
  /** Shows the X in the title's row. */
  onClose?: () => void;
  /** What takes the focus first; the dialog itself without one. */
  focus?: (sheet: HTMLElement) => HTMLElement | null | undefined;
  /** In place of giving the focus back to what had it. */
  onGone?: (opener: Element | null) => void;
  /** It can open over another dialog, which must not see its Escape and Tab. */
  over?: boolean;
  children: JSX.Element;
}) {
  let sheet: HTMLDivElement | undefined;
  onMount(() => {
    const opener = document.activeElement;
    const over = props.over === true;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (over) event.stopImmediatePropagation();
        props.onDismiss(event);
      } else if (event.key === "Tab" && sheet) {
        if (over) event.stopImmediatePropagation();
        if (keepInside(sheet, event)) event.preventDefault();
      }
    };
    window.addEventListener("keydown", onKey, over);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey, over);
      if (props.onGone) props.onGone(opener);
      else if (opener instanceof HTMLElement && opener.isConnected)
        opener.focus();
    });
    if (sheet) (props.focus?.(sheet) ?? sheet).focus();
  });
  return (
    <div
      class="sheet-backdrop"
      {...backdropDismiss(() => {
        props.onDismiss();
      })}
    >
      <div
        class={classes("sheet", props.class)}
        role={props.alert ? "alertdialog" : "dialog"}
        aria-modal="true"
        aria-labelledby={props.titleId}
        aria-describedby={props.describedBy}
        tabIndex={-1}
        ref={(el) => {
          sheet = el;
        }}
      >
        <header class="sheet-head">
          <h2 id={props.titleId}>{props.title}</h2>
          <Show when={props.onClose}>
            {(close) => (
              <IconButton
                flush
                label="Close"
                onClick={() => {
                  close()();
                }}
              >
                <CloseIcon />
              </IconButton>
            )}
          </Show>
        </header>
        {props.children}
      </div>
    </div>
  );
}

/** A dialog's answers, at its lower right. */
export function DialogActions(props: {
  class?: string;
  children: JSX.Element;
}) {
  return (
    <div class={classes("dialog-actions", props.class)}>{props.children}</div>
  );
}
