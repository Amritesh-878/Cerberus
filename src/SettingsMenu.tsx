import { createSignal, For, onCleanup, Show } from "solid-js";

import { GearIcon } from "./icons";
import type { Anchor } from "./place";
import { useKeys } from "./shortcutKeys";
import { IconButton } from "./ui/Button";
import { Menu, MenuItem } from "./ui/Menu";

/** What the gear's menu does, as the macOS menu's items of the same names do. */
export interface SettingsActions {
  settings: () => void;
  checkUpdates: () => void;
  shortcuts: () => void;
}

function GearMenu(props: {
  anchor: Anchor;
  actions: SettingsActions;
  onClose: () => void;
}) {
  const keys = useKeys();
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
    <Menu
      label="Settings menu"
      anchor={props.anchor}
      class="tab-menu"
      // Resizing moves the button the menu points at.
      closeOnResize
      onClose={() => {
        props.onClose();
      }}
    >
      <For each={items}>
        {(item) => (
          <MenuItem
            onClick={() => {
              // Closed first, since what it opens waits for any open menu.
              props.onClose();
              item.run();
            }}
            hint={item.keys()}
          >
            {item.label}
          </MenuItem>
        )}
      </For>
    </Menu>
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
      <IconButton
        label="Settings menu"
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
      </IconButton>
      <Show when={anchor()}>
        {(at) => (
          <GearMenu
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
