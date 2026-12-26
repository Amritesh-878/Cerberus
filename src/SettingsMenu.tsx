import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

import { backdropDismiss } from "./backdrop";
import { GearIcon } from "./icons";
import { type Anchor, placeBox } from "./place";
import { useKeys } from "./shortcutKeys";
import { moveFocus } from "./TabMenu";

/** What the gear's menu does, as the macOS menu's items of the same names do. */
export interface SettingsActions {
  settings: () => void;
  checkUpdates: () => void;
  shortcuts: () => void;
}

function Menu(props: {
  anchor: Anchor;
  actions: SettingsActions;
  onClose: () => void;
}) {
  let box: HTMLDivElement | undefined;
  const keys = useKeys();
  const [place, setPlace] = createSignal({ left: 0, top: 0 });
  onMount(() => {
    const size = {
      width: box?.offsetWidth ?? 0,
      height: box?.offsetHeight ?? 0,
    };
    setPlace(
      placeBox(props.anchor, size, { width: innerWidth, height: innerHeight }),
    );
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") props.onClose();
    };
    // Resizing moves the button the menu points at.
    const onResize = () => {
      props.onClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("resize", onResize);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onResize);
    });
    box?.querySelector("button")?.focus();
  });
  // Made once: rows made again when a save lands would drop the focus.
  const items = [
    {
      label: "Settings",
      keys: () => keys.of("settings"),
      run: () => {
        props.actions.settings();
      },
    },
    {
      label: "Check for updates",
      keys: () => "",
      run: () => {
        props.actions.checkUpdates();
      },
    },
    {
      label: "Keyboard shortcuts",
      keys: () => keys.of("shortcuts"),
      run: () => {
        props.actions.shortcuts();
      },
    },
  ];
  return (
    <div
      class="popover-backdrop"
      {...backdropDismiss(() => {
        props.onClose();
      })}
    >
      <div
        class="popover menu tab-menu"
        ref={(el) => {
          box = el;
        }}
        role="menu"
        tabIndex={-1}
        aria-label="Settings menu"
        style={{
          left: `${String(place().left)}px`,
          top: `${String(place().top)}px`,
        }}
        onKeyDown={(event) => {
          // The focus goes back to the gear first, so Tab moves on from there.
          if (event.key === "Tab") props.onClose();
          else if (moveFocus(event.currentTarget, event.key))
            event.preventDefault();
        }}
      >
        <For each={items}>
          {(item) => (
            <button
              type="button"
              class="menu-item"
              role="menuitem"
              onClick={() => {
                // Closed first, since what it opens waits for any open menu.
                props.onClose();
                item.run();
              }}
            >
              <span class="menu-text">{item.label}</span>
              <span class="menu-key">{item.keys()}</span>
            </button>
          )}
        </For>
      </div>
    </div>
  );
}

/** The gear at the foot of the sidebar, and its menu. */
export function SettingsButton(props: {
  actions: SettingsActions;
  /** Shortcuts wait while the menu is open. */
  onMenuOpen: (open: boolean) => void;
}) {
  let button: HTMLButtonElement | undefined;
  const [anchor, setAnchor] = createSignal<DOMRect>();
  const show = (at: DOMRect | undefined) => {
    setAnchor(at);
    props.onMenuOpen(at !== undefined);
  };
  onCleanup(() => {
    props.onMenuOpen(false);
  });
  return (
    <>
      <button
        type="button"
        class="icon-button"
        aria-label="Settings menu"
        aria-haspopup="menu"
        aria-expanded={anchor() !== undefined}
        title="Settings"
        ref={(el) => {
          button = el;
        }}
        onClick={() => {
          show(button?.getBoundingClientRect());
        }}
      >
        <GearIcon size={15} />
      </button>
      <Show when={anchor()}>
        {(at) => (
          <Menu
            anchor={at()}
            actions={props.actions}
            onClose={() => {
              show(undefined);
              button?.focus();
            }}
          />
        )}
      </Show>
    </>
  );
}
