import { createSignal, For, onCleanup, Show } from "solid-js";

import { type AccountId, type Profiles, savedColor } from "./accounts";
import { AccountTag } from "./AccountTag";
import { dismissAgyWarning } from "./agy";
import { AntigravityIcon } from "./icons";
import { type LiveWarning, readingTime, warningText } from "./live";
import { Button } from "./ui/Button";
import { NoteBar } from "./ui/NoteBar";

function createClock() {
  const [now, setNow] = createSignal(Date.now() / 1000);
  const timer = setInterval(() => setNow(Date.now() / 1000), 60_000);
  onCleanup(() => {
    clearInterval(timer);
  });
  return now;
}

/** Antigravity's low limit: said and dismissed, with nowhere to move as it has one login. */
export function AgyBanner(props: { warning: LiveWarning | null }) {
  const now = createClock();
  const running = () =>
    props.warning && props.warning.resetsAt > now() ? props.warning : undefined;
  return (
    <Show when={running()}>
      {(warning) => (
        <NoteBar
          tone="alert"
          role="status"
          class="tab-alert live-warning"
          icon={<AntigravityIcon size={12} />}
          text={
            <>
              {warningText("Antigravity", warning())} · as of{" "}
              {readingTime(warning().asOf)}
            </>
          }
        >
          <Button
            size="small"
            onClick={() => {
              dismissAgyWarning().catch((error: unknown) => {
                console.error("could not dismiss the warning:", error);
              });
            }}
          >
            Dismiss
          </Button>
        </NoteBar>
      )}
    </Show>
  );
}

/** The low-limit warnings whose popup was put off: Show opens it again over its tab, Dismiss ends it for the window. */
export function LiveBanner(props: {
  warnings: LiveWarning[];
  profiles: Profiles;
  /** The warned tab's title, or `undefined` when Show could open no move options for it. */
  showable: (warning: LiveWarning) => string | undefined;
  onShow: (warning: LiveWarning) => void;
  onDismiss: (account: AccountId) => void;
}) {
  const now = createClock();
  const nameOf = (id: AccountId) =>
    props.profiles.accounts.find((a) => a.id === id)?.name ?? "An account";

  return (
    <For each={props.warnings.filter((w) => w.resetsAt > now())}>
      {(warning) => (
        <NoteBar
          tone="alert"
          role="status"
          class="tab-alert live-warning"
          icon={
            <AccountTag
              id={warning.account}
              color={savedColor(props.profiles, warning.account)}
            />
          }
          text={
            <>
              {warningText(nameOf(warning.account), warning)} · as of{" "}
              {readingTime(warning.asOf)}
            </>
          }
        >
          <Show when={props.showable(warning)}>
            {(title) => (
              <Button
                size="small"
                title={`Show the move options for ${title()}`}
                onClick={() => {
                  props.onShow(warning);
                }}
              >
                Show
              </Button>
            )}
          </Show>
          <Button
            size="small"
            onClick={() => {
              props.onDismiss(warning.account);
            }}
          >
            Dismiss
          </Button>
        </NoteBar>
      )}
    </For>
  );
}
