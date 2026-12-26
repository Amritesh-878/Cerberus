import {
  createEffect,
  createResource,
  createSignal,
  Match,
  onCleanup,
  Show,
  Switch,
  untrack,
} from "solid-js";

import { workSummary } from "./closing";
import { ChevronIcon } from "./icons";
import { OWN_NOTES } from "./ownNotes";
import { ReleaseNotes } from "./ReleaseNotes";
import { SettingSwitch } from "./SettingSwitch";
import type { Confirming, Updates } from "./updateState";
import { type Running, updateAbout } from "./updates";

// Longer than a double-click, so its second click never reaches the restart button that took the first one's place.
const CLICK_GUARD_MS = 600;

function endsText(running: Running): string | undefined {
  return running.tabs.length === 0
    ? undefined
    : "Your tabs come back and resume their chats. Text you haven't sent is lost, and anything running in a shell tab ends.";
}

function RestartAsk(props: { asked: Confirming; updates: Updates }) {
  let restart: HTMLButtonElement | undefined;
  let shownAt = 0;
  createEffect(() => {
    const byClick = props.asked.clicked;
    shownAt = performance.now();
    // One that comes back by itself never takes the keyboard from a field being typed in.
    const free =
      document.activeElement === null ||
      document.activeElement === document.body;
    if (!byClick && !free) return;
    restart?.focus();
    restart?.closest("section")?.scrollIntoView({ block: "nearest" });
  });
  return (
    <div
      class="update-confirm"
      role="group"
      aria-labelledby="update-step"
      aria-describedby="update-ends"
    >
      <p id="update-step">
        <strong>Step 2 of 2: Cerberus will restart.</strong>
      </p>
      <div id="update-ends">
        <Show when={props.asked.downloaded}>
          <p>
            {props.asked.found.version} is downloaded. More is running than when
            you said yes, so Cerberus hasn't restarted.
          </p>
        </Show>
        <Show when={endsText(props.asked.running)}>
          {(text) => <p>{text()}</p>}
        </Show>
        <Show when={workSummary(props.asked.running.work)}>
          {(summary) => <p>Still running, and ends: {summary()}.</p>}
        </Show>
        <Show when={props.asked.running.services.length > 0}>
          <p>
            Services that stop:{" "}
            {props.asked.running.services.map((s) => s.name).join(", ")}. Only
            those set to start with Cerberus start again.
          </p>
        </Show>
      </div>
      <div class="update-actions">
        <button
          type="button"
          class="go"
          ref={(el) => {
            restart = el;
          }}
          onKeyDown={(event) => {
            // A key still held from the first step would press this one too.
            if (event.repeat) event.preventDefault();
          }}
          onClick={() => {
            if (performance.now() - shownAt < CLICK_GUARD_MS) return;
            props.updates.install(props.asked);
          }}
        >
          Restart and update now
        </button>
        <button
          type="button"
          onClick={() => {
            props.updates.cancel(props.asked);
          }}
        >
          Cancel
        </button>
      </div>
    </div>
  );
}

/** Checking, the two steps to an update, and its progress. */
function UpdateSteps(props: { updates: Updates }) {
  const step = () => props.updates.step();
  const found = () => {
    const now = step();
    return now.kind === "available" ? now : undefined;
  };
  const asked = () => {
    const now = step();
    return now.kind === "confirming" ? now : undefined;
  };
  const progress = () => {
    const now = step();
    return now.kind === "installing" ? now.line : undefined;
  };
  const failure = () => {
    const now = step();
    return now.kind === "failed" ? now.message : undefined;
  };
  const offered = () => found() ?? asked()?.found;

  return (
    <>
      <Switch>
        <Match when={step().kind === "checking"}>
          <p role="status">Checking…</p>
        </Match>
        <Match when={step().kind === "upToDate"}>
          <p role="status">Cerberus is up to date</p>
        </Match>
        <Match when={found()}>
          {(update) => (
            <div class="update-offer">
              <p role="status">{update().version} is available</p>
              <button
                type="button"
                ref={(el) => {
                  // The offer opens at the page's end, so its notes would start below the window.
                  queueMicrotask(() => {
                    el.closest("section")?.scrollIntoView({ block: "nearest" });
                  });
                }}
                onClick={() => {
                  props.updates.ask(update());
                }}
              >
                Update to {update().version}…
              </button>
            </div>
          )}
        </Match>
        <Match when={asked()}>
          {(now) => <RestartAsk asked={now()} updates={props.updates} />}
        </Match>
        <Match when={progress()}>
          {(line) => <p role="status">{line()}</p>}
        </Match>
        <Match when={failure()}>
          {(message) => (
            <p class="error" role="alert">
              {message()}
            </p>
          )}
        </Match>
      </Switch>
      <Show when={offered()?.notes ? offered() : undefined}>
        {(update) => (
          <>
            <p class="notes-of">
              New in {update().version}, which you don't have yet
            </p>
            <ReleaseNotes
              markdown={update().notes}
              label={`Release notes for ${update().version}`}
            />
          </>
        )}
      </Show>
      <Show when={props.updates.canCheck()}>
        <button
          type="button"
          onClick={() => {
            props.updates.check();
          }}
        >
          Check for updates
        </button>
      </Show>
    </>
  );
}

/** The running version's notes, closed until opened here or from the card after an update. */
function OwnNotes(props: { version: string; updates: Updates }) {
  const [open, setOpen] = createSignal(false);
  let toggle: HTMLButtonElement | undefined;
  const show = (block: ScrollLogicalPosition) => {
    setOpen(true);
    // About ends the page, so the notes open below the window; they are drawn by the next task.
    setTimeout(() => {
      toggle?.closest("section")?.scrollIntoView({ block });
    });
  };
  createEffect(() => {
    // An offer brings its own notes, so these fold and only one version's are in view.
    if (props.updates.step().kind === "available") setOpen(false);
  });
  createEffect(() => {
    if (!props.updates.toNotes()) return;
    toggle?.focus();
    show("start");
  });
  return (
    <>
      <button
        type="button"
        class="own-notes"
        aria-expanded={open()}
        ref={(el) => {
          toggle = el;
        }}
        onClick={() => {
          if (open()) setOpen(false);
          else show("nearest");
        }}
      >
        What's new in this version
        <ChevronIcon />
      </button>
      <Show when={open()}>
        <ReleaseNotes
          markdown={OWN_NOTES}
          label={`Release notes for ${props.version}`}
        />
      </Show>
    </>
  );
}

function OnStartSwitch(props: { updates: Updates; on: boolean }) {
  // The latest click, shown until every save is back, so a failed one falls back to what is saved.
  const [choice, setChoice] = createSignal<boolean>();
  const [error, setError] = createSignal<string>();
  let unsettled = 0;
  return (
    <SettingSwitch
      class="update-on-start"
      name="Check when Cerberus starts"
      description="Asks GitHub for the newest version, at most once a day. Nothing downloads by itself."
      checked={choice() ?? props.on}
      onChange={(on) => {
        setChoice(on);
        unsettled += 1;
        props.updates
          .checkOnStart(on)
          .then(
            () => {
              setError(undefined);
            },
            (e: unknown) => {
              setError(String(e));
            },
          )
          .finally(() => {
            unsettled -= 1;
            if (unsettled === 0) setChoice(undefined);
          });
      }}
    >
      <Show when={error()}>
        <p class="error">Setting not saved: {error()}</p>
      </Show>
    </SettingSwitch>
  );
}

/** The version, the check for a newer one, and whether that runs on start too. */
export function UpdateSetting(props: { updates: Updates; onStart: boolean }) {
  const [about] = createResource(updateAbout);
  let section: HTMLElement | undefined;
  const scrollHere = () => section?.scrollIntoView({ block: "start" });
  let answering = false;
  createEffect(() => {
    if (about.state !== "ready") return;
    const checking = props.updates.step().kind === "checking";
    if (props.updates.toAbout()) {
      answering = true;
      props.updates.atAbout();
      // A package manager's install has no check to start, as it has no button.
      if (!about().packageManaged && untrack(props.updates.canCheck))
        props.updates.check();
      scrollHere();
    } else if (answering && !checking) {
      // Again with the answer, since the page above may have grown while the check ran.
      answering = false;
      scrollHere();
    }
  });
  onCleanup(() => {
    props.updates.left();
  });

  return (
    <Show when={about()}>
      {(app) => (
        <section
          class="update-setting"
          ref={(el) => {
            section = el;
          }}
          onMouseDown={(event) => {
            // The second press of a double-click on step one would take the focus from step two's button.
            if (event.detail > 1) event.preventDefault();
          }}
        >
          <p>Cerberus {app().version}</p>
          <OwnNotes version={app().version} updates={props.updates} />
          <Show
            when={!app().packageManaged}
            fallback={
              <p class="hint">
                Installed by your package manager. Update it there.
              </p>
            }
          >
            <UpdateSteps updates={props.updates} />
            <OnStartSwitch updates={props.updates} on={props.onStart} />
          </Show>
        </section>
      )}
    </Show>
  );
}
