import { createEffect, createSignal, For, on, onCleanup, Show } from "solid-js";

import { pickFolder } from "./accounts";
import { FolderIcon } from "./icons";
import type { ProgramChoice } from "./pty";
import type { Draft } from "./services";
import { folderName } from "./tree";
import { Button } from "./ui/Button";
import { Field, Input, Note, Select, TextArea } from "./ui/Form";

/** The whole command on as many lines as it needs, and a word about it when even those don't fit. */
function WholeCommand(props: {
  command: string;
  onInput: (command: string) => void;
}) {
  let box: HTMLTextAreaElement | undefined;
  const [more, setMore] = createSignal(false);
  const fit = () => {
    if (!box) return;
    box.style.height = "auto";
    const borders = box.offsetHeight - box.clientHeight;
    box.style.height = `${String(box.scrollHeight + borders)}px`;
    // The style sheet caps the height, and past that it scrolls.
    setMore(box.scrollHeight > box.clientHeight + 1);
  };
  createEffect(() => {
    props.command;
    fit();
  });
  window.addEventListener("resize", fit);
  onCleanup(() => {
    window.removeEventListener("resize", fit);
  });
  return (
    <>
      <Field label="Command">
        <TextArea
          class="service-command whole"
          rows={1}
          spellcheck={false}
          value={props.command}
          ref={(el) => {
            box = el;
            // Measured once it is on the page.
            queueMicrotask(fit);
          }}
          onKeyDown={(event) => {
            // A command is one line.
            if (event.key === "Enter") event.preventDefault();
          }}
          onInput={(event) => {
            props.onInput(event.currentTarget.value);
          }}
        />
      </Field>
      <Show when={more()}>
        <Note>It's longer than this box. Scroll in it to read the rest.</Note>
      </Show>
    </>
  );
}

/** What a service is made of, for the form and for the popup that asks about a chat's. */
export function ServiceFields(props: {
  draft: Draft;
  onChange: (change: Partial<Draft>) => void;
  /** Installed shells. */
  shells: ProgramChoice[];
  /** The name of the one the Shell setting picks. */
  usualShell?: string;
  onError: (error: string) => void;
  /** The command and the folder in full, for someone who didn't write them. */
  whole?: boolean;
  /** The command isn't here yet. */
  loading?: boolean;
}) {
  const pick = () => {
    pickFolder(props.draft.folder ?? undefined).then(
      (folder) => {
        if (folder !== null) props.onChange({ folder });
      },
      (failure: unknown) => {
        props.onError(`Could not open the picker: ${String(failure)}`);
      },
    );
  };
  const folder = () => {
    if (props.draft.folder === null) return "Home folder";
    return props.whole ? props.draft.folder : folderName(props.draft.folder);
  };
  const usual = () =>
    props.usualShell === undefined
      ? "The Shell setting's"
      : `The Shell setting's, ${props.usualShell}`;
  return (
    <>
      <Field label="Name">
        <Input
          value={props.draft.name}
          onInput={(event) => {
            props.onChange({ name: event.currentTarget.value });
          }}
        />
      </Field>
      <Show
        when={props.whole}
        fallback={
          <Field label="Command">
            <Input
              class="service-command"
              spellcheck={false}
              disabled={props.loading}
              placeholder={props.loading ? "Reading…" : "npm run dev"}
              value={props.draft.command}
              onInput={(event) => {
                props.onChange({ command: event.currentTarget.value });
              }}
            />
          </Field>
        }
      >
        <WholeCommand
          command={props.draft.command}
          onInput={(command) => {
            props.onChange({ command });
          }}
        />
      </Show>
      <div class="env-row service-folder">
        <FolderIcon />
        <span
          class="env-name"
          classList={{ whole: props.whole }}
          title={props.draft.folder ?? "Your home folder"}
        >
          {folder()}
        </span>
        <span class="spacer" />
        <Button size="small" onClick={pick}>
          Choose folder…
        </Button>
      </div>
      <Field label="Shell">
        <Select
          value={props.draft.shell ?? ""}
          onChange={(event) => {
            const value = event.currentTarget.value;
            props.onChange({ shell: value === "" ? null : value });
          }}
        >
          <option value="">{usual()}</option>
          <For each={props.shells}>
            {(shell) => <option value={shell.id}>{shell.label}</option>}
          </For>
        </Select>
      </Field>
      <label class="service-check">
        <input
          type="checkbox"
          checked={props.draft.startWithApp}
          onChange={(event) => {
            props.onChange({ startWithApp: event.currentTarget.checked });
          }}
        />
        <span>Start with Cerberus</span>
      </label>
      <label class="service-check">
        <input
          type="checkbox"
          checked={props.draft.restart}
          onChange={(event) => {
            props.onChange({ restart: event.currentTarget.checked });
          }}
        />
        <span>Restart if it stops</span>
      </label>
    </>
  );
}
