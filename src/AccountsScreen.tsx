import { createResource, createSignal, For, Show } from "solid-js";

import { AccountsStep } from "./AccountsStep";
import {
  type Account,
  type AccountId,
  pickFolder,
  preselectedAccount,
  type Profiles,
  setDefaultAccount,
  setNewTabProgram,
  setShell,
  setStartFolder,
  setSuggestions,
  wrapperFailure,
} from "./accounts";
import { cliState, installCli, type Linked, linksCli } from "./cli";
import { PLATFORM } from "./keys";
import { defaultEntry, missingDefault, newTabEntries } from "./newTabs";
import { LiveSetting } from "./LiveSetting";
import { MessagesSetting } from "./MessagesSetting";
import type { ProgramChoice } from "./pty";
import type { Statuses } from "./statuses";
import { SettingSwitch } from "./SettingSwitch";
import { shellChoice, type Tab } from "./tab";
import { UpdateSetting } from "./UpdateSetting";
import type { Updates } from "./updateState";

/** Says, once, why `claude` typed in a shell tab runs without the tab's messages and live cards. */
function WrapperNote() {
  const [failure] = createResource(wrapperFailure);
  return (
    <Show when={failure()}>
      {(reason) => (
        <p class="setting-warning" role="note">
          Typing <code>claude</code> in a shell tab won't have messages:{" "}
          {reason()}
        </p>
      )}
    </Show>
  );
}

export function AccountsScreen(props: {
  profiles: Profiles;
  programs: ProgramChoice[];
  statuses: Statuses;
  alerts: boolean;
  onAlerts: (on: boolean) => void;
  onProfiles: (profiles: Profiles) => void;
  onOpen: (tab: Tab) => void;
  onMoveTabs: (from: AccountId, to: Account) => Promise<void>;
  updates: Updates;
  onShortcuts: () => void;
  onClose: () => void;
}) {
  return (
    <main class="walkthrough">
      <h1>Settings</h1>
      <h3>Accounts</h3>
      <AccountsStep
        profiles={props.profiles}
        programs={props.programs}
        statuses={props.statuses}
        onProfiles={props.onProfiles}
        onOpen={props.onOpen}
        onMoveTabs={props.onMoveTabs}
      />
      <h3>New tabs</h3>
      <section class="defaults">
        <NewTabProgramSetting
          profiles={props.profiles}
          programs={props.programs}
          onProfiles={props.onProfiles}
        />
        <DefaultAccountPicker
          profiles={props.profiles}
          onProfiles={props.onProfiles}
        />
        <ShellSetting
          profiles={props.profiles}
          programs={props.programs}
          onProfiles={props.onProfiles}
        />
        <StartFolderSetting
          profiles={props.profiles}
          onProfiles={props.onProfiles}
        />
      </section>
      <h3>Alerts</h3>
      <SettingSwitch
        class="alerts-setting"
        name="Desktop alerts"
        description="When a chat in a tab you're not looking at finishes, hits its limit or ends."
        checked={props.alerts}
        onChange={(on) => {
          props.onAlerts(on);
        }}
      />
      <SuggestionsSetting
        profiles={props.profiles}
        onProfiles={props.onProfiles}
      />
      <h3>Claude tabs</h3>
      <MessagesSetting
        profiles={props.profiles}
        onProfiles={props.onProfiles}
      />
      <LiveSetting profiles={props.profiles} onProfiles={props.onProfiles} />
      <WrapperNote />
      <Show when={linksCli(PLATFORM)}>
        <h3>Command line</h3>
        <CliInstall />
      </Show>
      <h3>Keyboard shortcuts</h3>
      <button
        type="button"
        onClick={() => {
          props.onShortcuts();
        }}
      >
        See and change shortcuts…
      </button>
      <h3>About</h3>
      <UpdateSetting
        updates={props.updates}
        onStart={props.profiles.checkUpdates === true}
      />
      <nav class="step-nav">
        <button
          type="button"
          onClick={() => {
            props.onClose();
          }}
        >
          Done
        </button>
      </nav>
    </main>
  );
}

// A failed save shows its error under the select.
function SavedSelect(props: {
  label: string;
  options: readonly { value: string | number; name: string }[];
  selected: string | number | null | undefined;
  save: (value: string) => Promise<Profiles>;
  onProfiles: (profiles: Profiles) => void;
}) {
  const [error, setError] = createSignal<string>();

  return (
    <>
      <label>
        {props.label}
        <select
          onChange={(event) => {
            props
              .save(event.currentTarget.value)
              .then((profiles) => {
                setError(undefined);
                props.onProfiles(profiles);
              })
              .catch((e: unknown) => {
                setError(String(e));
              });
          }}
        >
          <For each={props.options}>
            {(option) => (
              <option
                value={option.value}
                selected={option.value === props.selected}
              >
                {option.name}
              </option>
            )}
          </For>
        </select>
      </label>
      <Show when={error()}>
        <p class="error">{error()}</p>
      </Show>
    </>
  );
}

export function DefaultAccountPicker(props: {
  profiles: Profiles;
  onProfiles: (profiles: Profiles) => void;
}) {
  return (
    <SavedSelect
      label="New tabs use"
      options={props.profiles.accounts.map((a) => ({
        value: a.id,
        name: a.name,
      }))}
      selected={preselectedAccount(props.profiles)}
      save={(value) => setDefaultAccount(Number(value))}
      onProfiles={props.onProfiles}
    />
  );
}

// The select's value for no saved program.
const ASK = "";

function NewTabProgramSetting(props: {
  profiles: Profiles;
  programs: ProgramChoice[];
  onProfiles: (profiles: Profiles) => void;
}) {
  const shown = () => defaultEntry(props.profiles, props.programs);
  // Kept apart from asking when nothing can stand in for it, or asking could not be picked.
  const unavailable = () => {
    const saved = props.profiles.newTabProgram;
    return saved === null || shown() ? [] : [saved];
  };
  return (
    <>
      <SavedSelect
        label="New tabs open"
        options={[
          { value: ASK, name: "Ask every time" },
          ...newTabEntries(props.profiles, props.programs).map((e) => ({
            value: e.id,
            name: e.label,
          })),
          ...unavailable().map((id) => ({
            value: id,
            name: "Your saved program (not found)",
          })),
        ]}
        selected={shown()?.id ?? unavailable()[0] ?? ASK}
        save={(value) => setNewTabProgram(value === ASK ? null : value)}
        onProfiles={props.onProfiles}
      />
      <Show when={missingDefault(props.profiles, props.programs)}>
        {(missing) => (
          <p class="hint">
            {missing()} isn't installed, so new tabs open{" "}
            {shown()?.label ?? "the picker"} until it is.
          </p>
        )}
      </Show>
    </>
  );
}

function ShellSetting(props: {
  profiles: Profiles;
  programs: ProgramChoice[];
  onProfiles: (profiles: Profiles) => void;
}) {
  return (
    <SavedSelect
      label="Which shell should the Shell button open?"
      options={props.programs
        .filter((p) => p.isShell && p.program !== null)
        .map((shell) => ({ value: shell.id, name: shell.label }))}
      selected={shellChoice(props.profiles, props.programs)?.id}
      save={setShell}
      onProfiles={props.onProfiles}
    />
  );
}

function SuggestionsSetting(props: {
  profiles: Profiles;
  onProfiles: (profiles: Profiles) => void;
}) {
  // The latest click, shown until every queued save is back, so an earlier reply cannot flip the box.
  const [choice, setChoice] = createSignal<boolean>();
  const [error, setError] = createSignal<string>();
  let unsettled = 0;
  const save = (on: boolean) => {
    setChoice(on);
    unsettled += 1;
    setSuggestions(on)
      .then(
        (profiles) => {
          setError(undefined);
          props.onProfiles(profiles);
        },
        (e: unknown) => {
          setError(String(e));
        },
      )
      .finally(() => {
        unsettled -= 1;
        if (unsettled === 0) setChoice(undefined);
      });
  };

  return (
    <>
      <h3>Shell tabs</h3>
      <SettingSwitch
        class="suggestions-setting"
        name="Suggestions from history"
        description="Grey text from your history as you type, in zsh and PowerShell 7; Right arrow takes it."
        newTabsOnly
        checked={choice() ?? props.profiles.suggestions}
        onChange={save}
      >
        <Show when={error()}>
          <p class="error">Suggestions setting not saved: {error()}</p>
        </Show>
      </SettingSwitch>
    </>
  );
}

function StartFolderSetting(props: {
  profiles: Profiles;
  onProfiles: (profiles: Profiles) => void;
}) {
  const [error, setError] = createSignal<string>();
  const save = (folder: string | null) => {
    setStartFolder(folder)
      .then((profiles) => {
        setError(undefined);
        props.onProfiles(profiles);
      })
      .catch((e: unknown) => {
        setError(String(e));
      });
  };

  return (
    <div class="start-folder">
      New project opens the folder picker in:{" "}
      <span class="program">
        {props.profiles.startFolder ?? "the last folder picked"}
      </span>{" "}
      <button
        type="button"
        onClick={() => {
          pickFolder()
            .then((dir) => {
              if (dir !== null) save(dir);
            })
            .catch((e: unknown) => {
              setError(String(e));
            });
        }}
      >
        Change…
      </button>
      <Show when={props.profiles.startFolder !== null}>
        {" "}
        <button
          type="button"
          onClick={() => {
            save(null);
          }}
        >
          Clear
        </button>
      </Show>
      <Show when={error()}>
        <p class="error">{error()}</p>
      </Show>
    </div>
  );
}

/** Links the `cerberus` command, since a macOS or Linux app can't put itself on `PATH` the way the Windows installer does. */
export function CliInstall() {
  const [linked, setLinked] = createSignal<Linked>();
  const [error, setError] = createSignal<string>();
  // Two links made at once would race to replace each other.
  const [busy, setBusy] = createSignal(false);
  const [state, setState] = createSignal<string>();
  const readState = () => {
    cliState().then(setState, (e: unknown) => {
      setState(undefined);
      console.error("could not read what the cerberus command runs:", e);
    });
  };
  readState();

  return (
    <div class="cli-install">
      <Show when={state()}>
        {(line) => <p class="hint cli-state">{line()}</p>}
      </Show>
      <button
        type="button"
        disabled={busy()}
        onClick={() => {
          setBusy(true);
          installCli()
            .then((result) => {
              setError(undefined);
              setLinked(result);
              readState();
            })
            .catch((e: unknown) => {
              setLinked(undefined);
              setError(String(e));
            })
            .finally(() => {
              setBusy(false);
            });
        }}
      >
        Install <code>cerberus</code> command
      </button>
      <Show when={linked()}>
        {(result) => (
          <>
            <p class="cli-result">{result().message}</p>
            <Show when={result().pathLine}>
              {(line) => (
                <pre>
                  <code>{line()}</code>
                </pre>
              )}
            </Show>
          </>
        )}
      </Show>
      <Show when={error()}>
        <p class="error">{error()}</p>
      </Show>
    </div>
  );
}
