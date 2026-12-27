import { For, Show } from "solid-js";

import { AppIcon, ChevronIcon, WarnIcon } from "./icons";
import { keyHelp } from "./keys";
import { useKeys } from "./shortcutKeys";
import { type Gap, GAP_TEXT } from "./steps";
import { Button, type ButtonKind } from "./ui/Button";
import { Actions } from "./ui/Ask";

/** The start page: what to do next, what setup still lacks, and the keys. */
export function Home(props: {
  /** The project the last shown tab is in, where the main button opens a new tab. */
  project: string | undefined;
  /** The main button, named for the program it opens. */
  newTabLabel: string;
  hasProjects: boolean;
  gaps: readonly Gap[];
  treeError: string | undefined;
  treeNotice: string | undefined;
  onNewTab: (button: DOMRect | undefined) => void;
  onPickTab: (anchor: DOMRect) => void;
  onNewProject: () => void;
  onSetup: (gap: Gap) => void;
}) {
  // The box opens under the whole button, whichever half was pressed.
  let split: HTMLDivElement | undefined;
  const keys = useKeys();
  return (
    <main class="home">
      <header class="home-head">
        <AppIcon size={32} />
        <h1>Cerberus</h1>
      </header>
      <Show when={props.treeNotice}>
        {(notice) => <p class="hint">{notice()}</p>}
      </Show>
      <Show when={props.treeError}>
        {(error) => (
          <p class="error">{error()}. Tabs opened now won't be saved.</p>
        )}
      </Show>
      <Show when={props.gaps[0]}>
        {(first) => (
          <div class="home-setup" role="status">
            <p class="home-setup-title">Setup isn't finished</p>
            <ul>
              <For each={props.gaps}>
                {(gap) => (
                  <li>
                    <WarnIcon />
                    {GAP_TEXT[gap]}
                  </li>
                )}
              </For>
            </ul>
            <Button
              onClick={() => {
                props.onSetup(first());
              }}
            >
              Finish setup
            </Button>
          </div>
        )}
      </Show>
      <Show
        when={props.hasProjects && props.project}
        fallback={
          <>
            <p class="home-lead">Add a project</p>
            <p class="hint">
              A project is a folder. Every tab in it starts there.
            </p>
            <Actions>
              <NewProjectButton kind="primary" onClick={props.onNewProject} />
            </Actions>
          </>
        }
      >
        {(project) => (
          <Actions>
            <div
              class="split-button"
              ref={(el) => {
                split = el;
              }}
            >
              <Button
                kind="primary"
                size="large"
                title={`In ${project()}`}
                onClick={() => {
                  props.onNewTab(split?.getBoundingClientRect());
                }}
              >
                {props.newTabLabel}
              </Button>
              <Button
                kind="primary"
                size="large"
                class="split-arrow"
                aria-label="New tab options"
                aria-haspopup="dialog"
                title={keys.hint("New tab options", "pickTab")}
                onClick={() => {
                  if (split) props.onPickTab(split.getBoundingClientRect());
                }}
              >
                <ChevronIcon />
              </Button>
            </div>
            <NewProjectButton kind="secondary" onClick={props.onNewProject} />
          </Actions>
        )}
      </Show>
      <p class="home-label">Keys</p>
      <dl class="home-keys">
        <For each={keyHelp(undefined, keys.bindings())}>
          {(help) => (
            <>
              <dt>{help.does}</dt>
              <dd>
                <For each={help.keys}>{(combo) => <kbd>{combo}</kbd>}</For>
              </dd>
            </>
          )}
        </For>
      </dl>
    </main>
  );
}

function NewProjectButton(props: { kind: ButtonKind; onClick: () => void }) {
  return (
    <Button
      kind={props.kind}
      size="large"
      onClick={() => {
        props.onClick();
      }}
    >
      New project
    </Button>
  );
}
