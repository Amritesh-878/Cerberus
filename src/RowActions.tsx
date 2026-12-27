import { For } from "solid-js";

import { MenuItem, RowMenu } from "./ui/Menu";

export interface RowAction {
  label: string;
  title?: string;
  pick: () => void;
}

/** A row's ⋯ menu of actions, each of which closes it. */
export function RowActions(props: { items: RowAction[]; onClose: () => void }) {
  return (
    <RowMenu
      onClose={() => {
        props.onClose();
      }}
    >
      <For each={props.items}>
        {(item) => (
          <MenuItem
            title={item.title}
            onClick={() => {
              props.onClose();
              item.pick();
            }}
          >
            {item.label}
          </MenuItem>
        )}
      </For>
    </RowMenu>
  );
}
