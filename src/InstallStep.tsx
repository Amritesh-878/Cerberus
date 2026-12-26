import { createResource, createSignal, For, Show, untrack } from "solid-js";

import type { Profiles } from "./accounts";
import { CheckIcon, ChevronIcon, ProgramIcon } from "./icons";
import { agyUpdate, type ProgramChoice } from "./pty";
import { otherClis } from "./steps";
import { installed, OTHER_CLIS, shellChoice, type Tab, tabFor } from "./tab";

interface Props {
  profiles: Profiles;
  programs: ProgramChoice[];
  programsError: unknown;
  onOpen: (tab: Tab) => void;
  onRecheck: () => void;
}

export function InstallStep(props: Props) {
  // Asked again with every new list, so Check again sees an update.
  const [update] = createResource(
    () => installed(props.programs, "agy"),
    agyUpdate,
  );
  const listed = () =>
    ["claude", ...OTHER_CLIS].filter((id) =>
      props.programs.some((p) => p.id === id),
    );
  const others = () =>
    installed(props.programs, "claude") ? [] : otherClis(props.programs);

  return (
    <section>
      <Show when={props.programsError !== undefined}>
        <p class="error">
          Could not list programs: {String(props.programsError)}
        </p>
      </Show>
      <Show
        when={listed().length > 0}
        fallback={
          <Show
            when={props.programsError !== undefined}
            fallback={<p class="hint">Looking for programs…</p>}
          >
            <p class="step-actions">
              <button
                type="button"
                onClick={() => {
                  props.onRecheck();
                }}
              >
                Check again
              </button>
            </p>
          </Show>
        }
      >
        {/* Listed by id, so a row stays open when the programs are listed again. */}
        <ul class="install-list">
          <For each={listed()}>
            {(id) => (
              <InstallRow
                {...props}
                id={id}
                update={id === "agy" ? (update() ?? null) : null}
              />
            )}
          </For>
        </ul>
      </Show>
      <Show when={others().length > 0}>
        <p class="hint">{othersNote(others())}</p>
      </Show>
    </section>
  );
}

function othersNote(others: readonly ProgramChoice[]): string {
  const names = others.map((o) => o.label).join(" and ");
  return others.length === 1
    ? `${names} is installed, so tabs can run it now. Accounts are only for Claude Code: ${names} signs in by itself, in its own tab.`
    : `${names} are installed, so tabs can run them now. Accounts are only for Claude Code: each of these signs in by itself, in its own tab.`;
}

function InstallRow(
  props: Props & {
    id: string;
    /** Updates the installed program when it is too old. */
    update: string | null;
  },
) {
  // Claude Code is the main program, so its command shows without a click.
  const [open, setOpen] = createSignal(untrack(() => props.id === "claude"));
  const choice = () => props.programs.find((p) => p.id === props.id);
  const label = () => choice()?.label ?? props.id;
  const path = () => choice()?.program ?? null;
  const ready = () => path() !== null && props.update === null;
  const command = () => props.update ?? choice()?.installCommand ?? null;
  const named = () => choice()?.installShell ?? null;
  const shell = () => {
    const id = named();
    return id === null
      ? shellChoice(props.profiles, props.programs)
      : installed(props.programs, id);
  };
  const shellLabel = () => {
    const id = named();
    const inList = props.programs.find((p) => p.id === id)?.label;
    return shell()?.label ?? inList ?? "a terminal";
  };
  const openInstaller = () => {
    const using = shell();
    const input = command();
    const tab =
      using &&
      input !== null &&
      tabFor(using, { account: null, cwd: null, input });
    if (tab) props.onOpen(tab);
  };
  const title = () => (
    <>
      <ProgramIcon program={props.id} />
      <span class="install-name">{label()}</span>
      <Show when={path()}>
        {(at) => (
          <span class="install-path" title={at()}>
            {at()}
          </span>
        )}
      </Show>
    </>
  );

  return (
    <li>
      <Show
        when={!ready()}
        fallback={
          <div class="install-head">
            {title()}
            <span class="install-state ok">
              <CheckIcon /> Installed
            </span>
          </div>
        }
      >
        <button
          type="button"
          class="install-head"
          aria-expanded={open()}
          onClick={() => setOpen(!open())}
        >
          {title()}
          <span
            class="install-state"
            classList={{ old: props.update !== null }}
          >
            {props.update === null ? "Not installed" : "Too old"}
            <ChevronIcon />
          </span>
        </button>
        <Show when={open()}>
          <div class="install-body">
            <p>
              {props.update === null
                ? `${label()} isn't installed yet. To install it, run this in `
                : `This ${label()} runs, but it is too old for Cerberus to follow its chats. To update it, run this in `}
              {shellLabel()}:
            </p>
            <Show when={choice()?.searched}>
              {(searched) => <p class="hint">{searched()}</p>}
            </Show>
            <pre>{command()}</pre>
            <p class="step-actions">
              <button
                type="button"
                disabled={shell() === undefined || command() === null}
                onClick={openInstaller}
              >
                Open in {shellLabel()}
              </button>
              <button
                type="button"
                onClick={() => {
                  props.onRecheck();
                }}
              >
                Check again
              </button>
            </p>
            <p class="hint">
              The command is typed for you to run. Close the tab after.
              {props.update === null && " Still missing? Restart Cerberus."}
            </p>
          </div>
        </Show>
      </Show>
    </li>
  );
}
