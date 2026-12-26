import { createSignal, onCleanup, onMount } from "solid-js";

import { backdropDismiss } from "./backdrop";
import { type PickedLink, webAddress } from "./links";
import { placeBox } from "./place";
import { moveFocus } from "./TabMenu";

/** The menu of a link right-clicked in a terminal, headed by where the link really goes. */
export function LinkMenu(props: {
  link: PickedLink;
  onCopy: (url: string) => void;
  onOpen: (url: string) => void;
  onDismiss: () => void;
}) {
  let box: HTMLDivElement | undefined;
  const [size, setSize] = createSignal({ width: 0, height: 0 });
  const position = () => {
    const { x, y } = props.link;
    const place = placeBox({ left: x, right: x, top: y, bottom: y }, size(), {
      width: innerWidth,
      height: innerHeight,
    });
    return { left: `${String(place.left)}px`, top: `${String(place.top)}px` };
  };
  onMount(() => {
    setSize({ width: box?.offsetWidth ?? 0, height: box?.offsetHeight ?? 0 });
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") props.onDismiss();
    };
    // Resizing moves the text the menu points at.
    const onResize = () => {
      props.onDismiss();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("resize", onResize);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onResize);
    });
    box?.querySelector("button")?.focus();
  });
  const address = () => webAddress(props.link.url) ?? props.link.url;
  return (
    <div
      class="popover-backdrop"
      {...backdropDismiss(() => {
        props.onDismiss();
      })}
    >
      <div
        class="popover menu tab-menu"
        ref={(el) => {
          box = el;
        }}
        role="menu"
        tabIndex={-1}
        aria-label="Link menu"
        style={position()}
        onKeyDown={(event) => {
          if (moveFocus(event.currentTarget, event.key)) event.preventDefault();
        }}
      >
        <p class="menu-note-line link-address" title={address()}>
          {address()}
        </p>
        <hr class="menu-sep" />
        <button
          type="button"
          class="menu-item"
          role="menuitem"
          onClick={() => {
            props.onCopy(props.link.url);
          }}
        >
          <span class="menu-text">Copy link</span>
        </button>
        <button
          type="button"
          class="menu-item"
          role="menuitem"
          onClick={() => {
            props.onOpen(props.link.url);
          }}
        >
          <span class="menu-text">Open link</span>
        </button>
      </div>
    </div>
  );
}
