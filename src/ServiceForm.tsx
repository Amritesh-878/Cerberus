import { createSignal, Show, untrack } from "solid-js";

import { DiscardAsk } from "./DiscardAsk";
import type { ProgramChoice } from "./pty";
import { ServiceFields } from "./ServiceFields";
import {
  BLANK,
  type Draft,
  devServerDraft,
  portOf,
  type ServiceRow,
  presetOf,
  serviceCommand,
  tunnelDraft,
} from "./services";
import { Button } from "./ui/Button";
import { Dialog, DialogActions } from "./ui/Dialog";
import { Input, Note } from "./ui/Form";

/** Adds a service, or edits one; nothing is saved until Save. */
export function ServiceForm(props: {
  /** The service being edited; absent adds a new one. */
  editing?: ServiceRow;
  /** Installed shells. */
  shells: ProgramChoice[];
  onSave: (draft: Draft) => Promise<void>;
  onClose: () => void;
}) {
  const start = untrack(() => props.editing);
  const [draft, setDraft] = createSignal<Draft>(
    start
      ? {
          name: start.name,
          command: "",
          folder: start.folder,
          shell: start.shell,
          startWithApp: start.startWithApp,
          restart: start.restart,
        }
      : BLANK,
  );
  const [asking, setAsking] = createSignal(false);
  const [port, setPort] = createSignal("5173");
  const [error, setError] = createSignal<string>();
  const [saving, setSaving] = createSignal(false);
  const [loaded, setLoaded] = createSignal(start === undefined);
  const set = (change: Partial<Draft>) => {
    setDraft((now) => ({ ...now, ...change }));
  };
  // What the form held once it was ready, so only the user's edits count as unsaved.
  const [baseline, setBaseline] = createSignal(untrack(draft));
  const [discarding, setDiscarding] = createSignal(false);
  const dirty = () => JSON.stringify(draft()) !== JSON.stringify(baseline());

  // Asked for only while editing, so the command is in the webview no longer than the form is open.
  if (start) {
    serviceCommand(start.id).then(
      (command) => {
        set({ command });
        // Edits made while it loaded are still unsaved, so only the command joins what was there.
        setBaseline((was) => ({ ...was, command }));
        setLoaded(true);
      },
      (failure: unknown) => setError(String(failure)),
    );
  }

  const close = () => {
    if (!saving()) props.onClose();
  };
  // Escape and the backdrop are easy to hit by accident, so unsaved edits ask first.
  const leave = () => {
    if (saving()) return;
    if (discarding()) setDiscarding(false);
    else if (dirty()) setDiscarding(true);
    else props.onClose();
  };

  const useTunnel = () => {
    const chosen = portOf(port());
    if (chosen === undefined) {
      setError("The port is a number from 1 to 65535");
      return;
    }
    setError(undefined);
    setDraft((now) => tunnelDraft(chosen, now));
    setAsking(false);
  };
  const save = () => {
    setSaving(true);
    props
      .onSave(draft())
      .then(props.onClose, (failure: unknown) => setError(String(failure)))
      .finally(() => setSaving(false));
  };

  return (
    <Dialog
      titleId="service-title"
      title={start ? `Edit ${start.name}` : "New service"}
      class="env-dialog service-form"
      onDismiss={leave}
      onClose={close}
      focus={(sheet) => sheet.querySelector<HTMLElement>("input")}
    >
      <Show when={!start}>
        <div class="service-presets">
          <span>Start from</span>
          <Button
            size="small"
            class="preset"

            aria-expanded={asking()}
            aria-pressed={presetOf(draft().command) === "tunnel"}
            onClick={() => setAsking((now) => !now)}
          >
            cloudflared tunnel
          </Button>
          <Button
            size="small"
            class="preset"

            aria-pressed={presetOf(draft().command) === "dev"}
            onClick={() => {
              setAsking(false);
              setDraft((now) => devServerDraft(now));
            }}
          >
            Dev server
          </Button>
        </div>
        <Show when={asking()}>
          <div class="service-port">
            <label>
              <span>Local port</span>
              <Input
                inputMode="numeric"
                value={port()}
                onInput={(event) => setPort(event.currentTarget.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") useTunnel();
                }}
              />
            </label>
            <Button size="small" onClick={useTunnel}>
              Fill in
            </Button>
          </div>
        </Show>
      </Show>
      <ServiceFields
        draft={draft()}
        onChange={set}
        shells={props.shells}
        onError={setError}
        loading={!loaded()}
      />
      <Note>
        Runs hidden and stops when Cerberus closes. The command is saved with
        Cerberus's settings.
      </Note>
      <div class="service-foot">
        <Show when={error()}>
          {(message) => (
            <p class="error" role="alert">
              {message()}
            </p>
          )}
        </Show>
        <Show when={discarding()}>
          <DiscardAsk onDiscard={close} onKeep={() => setDiscarding(false)} />
        </Show>
        <DialogActions>
          <Button onClick={close}>Cancel</Button>
          <Button
            kind="primary"
            disabled={saving() || !loaded()}
            onClick={save}
          >
            Save
          </Button>
        </DialogActions>
      </div>
    </Dialog>
  );
}
