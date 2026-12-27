import { createSignal, type JSX, onCleanup, onMount } from "solid-js";

import { backdropDismiss } from "../backdrop";
import { type Anchor, placeBox, type Side } from "../place";
import { classes } from "./Button";

/** Calls `onClose` on Escape while the caller is on the page. */
export function useEscape(onClose: () => void): void {
  onMount(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
    });
  });
}

/** A box beside what opened it, kept inside the window; Escape and a click outside close it. */
export function Popover(props: {
  role: "menu" | "dialog";
  label: string;
  /** Centred near the window's top without one. */
  anchor: Anchor | undefined;
  side?: Side;
  class?: string;
  busy?: boolean;
  /** For an anchor that moves with the window, such as text in a terminal. */
  closeOnResize?: boolean;
  onKeyDown?: (event: KeyboardEvent) => void;
  onClose: () => void;
  ref?: (el: HTMLDivElement) => void;
  children: JSX.Element;
}) {
  let box: HTMLDivElement | undefined;
  const [size, setSize] = createSignal({ width: 0, height: 0 });
  const [viewport, setViewport] = createSignal({
    width: innerWidth,
    height: innerHeight,
  });
  const position = () => {
    const place = placeBox(props.anchor, size(), viewport(), props.side);
    return { left: `${String(place.left)}px`, top: `${String(place.top)}px` };
  };
  const measure = () => {
    setSize({ width: box?.offsetWidth ?? 0, height: box?.offsetHeight ?? 0 });
  };
  useEscape(() => {
    props.onClose();
  });
  onMount(() => {
    measure();
    const onResize = () => {
      if (props.closeOnResize) props.onClose();
      else setViewport({ width: innerWidth, height: innerHeight });
    };
    // A question in the lines' place has another height.
    const observer = new ResizeObserver(measure);
    if (box) observer.observe(box);
    window.addEventListener("resize", onResize);
    onCleanup(() => {
      observer.disconnect();
      window.removeEventListener("resize", onResize);
    });
  });
  return (
    <div
      class="popover-backdrop"
      {...backdropDismiss(() => {
        props.onClose();
      })}
    >
      <div
        class={classes("popover", "menu", props.class)}
        ref={(el) => {
          box = el;
          props.ref?.(el);
        }}
        role={props.role}
        tabIndex={-1}
        aria-label={props.label}
        aria-busy={props.busy}
        style={position()}
        onKeyDown={(event) => {
          props.onKeyDown?.(event);
        }}
      >
        {props.children}
      </div>
    </div>
  );
}
