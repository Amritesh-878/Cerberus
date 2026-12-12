import { createResource, createSignal, Match, Show, Switch } from "solid-js";

import {
  type Checked,
  checkForUpdate,
  installUpdate,
  updateAbout,
} from "./updates";

type Found = Extract<Checked, { kind: "available" }>;

type Step =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "upToDate" }
  | Found
  | { kind: "confirming"; found: Found }
  | { kind: "installing"; line: string }
  | { kind: "failed"; message: string };

// The core's reasons end in a full stop or not, and a message gets exactly one.
function sentence(text: string): string {
  return /[.!?]$/.test(text) ? text : `${text}.`;
}

/** The version, and an update check that runs only when the button is pressed. */
export function UpdateSetting(props: { tabsRunning: boolean }) {
  const [about] = createResource(updateAbout);
  const [step, setStep] = createSignal<Step>({ kind: "idle" });

  const found = () => {
    const now = step();
    return now.kind === "available" ? now : undefined;
  };
  const confirming = () => {
    const now = step();
    return now.kind === "confirming" ? now.found : undefined;
  };
  const progress = () => {
    const now = step();
    return now.kind === "installing" ? now.line : undefined;
  };
  const failure = () => {
    const now = step();
    return now.kind === "failed" ? now.message : undefined;
  };
  const canCheck = () => ["idle", "upToDate", "failed"].includes(step().kind);

  const check = () => {
    setStep({ kind: "checking" });
    checkForUpdate().then(
      (checked) => {
        setStep(checked);
      },
      (e: unknown) => {
        setStep({
          kind: "failed",
          message: sentence(`Couldn't check for updates: ${String(e)}`),
        });
      },
    );
  };
  const install = () => {
    setStep({ kind: "installing", line: "Downloading…" });
    // On success Cerberus restarts, so only a failure comes back here.
    installUpdate((line) => {
      setStep({ kind: "installing", line });
    }).catch((e: unknown) => {
      setStep({
        kind: "failed",
        message: sentence(`Couldn't update: ${String(e)}`),
      });
    });
  };

  return (
    <Show when={about()}>
      {(app) => (
        <section class="update-setting">
          <p>Cerberus {app().version}</p>
          <Show
            when={!app().packageManaged}
            fallback={
              <p class="hint">
                Installed by your package manager. Update it there.
              </p>
            }
          >
            <Switch>
              <Match when={step().kind === "checking"}>
                <p role="status">Checking…</p>
              </Match>
              <Match when={step().kind === "upToDate"}>
                <p role="status">Cerberus is up to date</p>
              </Match>
              <Match when={found()}>
                {(update) => (
                  <>
                    <p role="status">{update().version} is available</p>
                    <Show when={update().notes}>
                      <pre class="update-notes">{update().notes}</pre>
                    </Show>
                    <button
                      type="button"
                      onClick={() => {
                        if (props.tabsRunning) {
                          setStep({ kind: "confirming", found: update() });
                        } else {
                          install();
                        }
                      }}
                    >
                      Update and restart
                    </button>
                  </>
                )}
              </Match>
              <Match when={confirming()}>
                {(update) => (
                  <>
                    <p role="status">
                      Cerberus will restart. Your tabs come back and resume
                      their chats.
                    </p>
                    <div class="update-actions">
                      <button type="button" onClick={install}>
                        Update and restart
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setStep(update());
                        }}
                      >
                        Cancel
                      </button>
                    </div>
                  </>
                )}
              </Match>
              <Match when={progress()}>
                {(line) => <p role="status">{line()}</p>}
              </Match>
              <Match when={failure()}>
                {(message) => <p class="error">{message()}</p>}
              </Match>
            </Switch>
            <Show when={canCheck()}>
              <button type="button" onClick={check}>
                Check for updates
              </button>
            </Show>
          </Show>
        </section>
      )}
    </Show>
  );
}
