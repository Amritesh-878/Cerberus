import { createUniqueId, type JSX, Show } from "solid-js";

/** A checkbox beside a short name with a one-line description; the whole row toggles it. */
export function SettingSwitch(props: {
  class: string;
  name: string;
  description: string;
  /** Set for settings that reach only tabs started after a change. */
  newTabsOnly?: boolean;
  /** What a change reaches at once all the same, as a sentence. */
  exceptFor?: string;
  checked: boolean;
  onChange: (on: boolean) => void;
  /** Shown under the row, such as a save error. */
  children?: JSX.Element;
}) {
  const id = createUniqueId();
  return (
    <div class={`setting-switch ${props.class}`}>
      <label for={`${id}-box`}>
        <input
          id={`${id}-box`}
          type="checkbox"
          aria-labelledby={`${id}-name`}
          aria-describedby={
            props.newTabsOnly ? `${id}-about ${id}-new` : `${id}-about`
          }
          checked={props.checked}
          onChange={(event) => {
            props.onChange(event.currentTarget.checked);
          }}
        />
        <span class="setting-text">
          <span class="setting-name" id={`${id}-name`}>
            {props.name}
          </span>
          <span class="setting-description" id={`${id}-about`}>
            {props.description}
          </span>
          <Show when={props.newTabsOnly}>
            <span class="setting-description" id={`${id}-new`}>
              Applies to tabs started after a change.
              <Show when={props.exceptFor}> {props.exceptFor}</Show>
            </span>
          </Show>
        </span>
      </label>
      {props.children}
    </div>
  );
}
