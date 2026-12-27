import { createSignal, onCleanup, onMount, Show } from "solid-js";

import { type AccountId, accountSignIn, type SignIn } from "./accounts";
import { Button } from "./ui/Button";
import { Dialog, DialogActions } from "./ui/Dialog";
import { NoteBar } from "./ui/NoteBar";

// A file read in the core; Claude Code writes the login once the browser step is done.
const CHECK_MS = 1500;

/** Says that the account's folder now holds a login; Done closes the sign-in tab. */
function SignedInPopup(props: {
  account: string;
  shown: string | null;
  onDone: () => void;
  onKeep: () => void;
}) {
  let done: HTMLButtonElement | undefined;
  return (
    <Dialog
      alert
      titleId="signed-in-title"
      title={`Signed in to ${props.account}${props.shown === null ? "" : ` as ${props.shown}`}`}
      class="notice-popup"
      onDismiss={(event) => {
        event?.preventDefault();
        props.onKeep();
      }}
      focus={() => done}
      onGone={() => {
        document
          .querySelector<HTMLElement>(".tab-view.shown .xterm-helper-textarea")
          ?.focus();
      }}
    >
      <DialogActions>
        <Button
          onClick={() => {
            props.onKeep();
          }}
        >
          Keep the tab open
        </Button>
        <Button
          kind="primary"
          ref={(el) => {
            done = el;
          }}
          onClick={() => {
            props.onDone();
          }}
        >
          Done
        </Button>
      </DialogActions>
    </Dialog>
  );
}

/** A sign-in tab's bar; it stays mounted while the tab exists, so the login is watched from the tab's start. */
export function SignInBar(props: {
  account: { id: AccountId; name: string };
  /** The tab is on screen, so the bar and the popup show. */
  shown: boolean;
  /** `login`: the one this tab saw arrive, so the app takes it as asked for. */
  onDone: (login: SignIn | undefined) => void;
}) {
  const [signedIn, setSignedIn] = createSignal<SignIn>();
  const [kept, setKept] = createSignal(false);
  const popup = () => (kept() ? undefined : signedIn());
  onMount(() => {
    // Read once: a sign-in tab belongs to one account for its whole life.
    const id = props.account.id;
    let first: string | null | undefined;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const check = () => {
      accountSignIn(id)
        .then((login) => {
          if (stopped) return;
          const mark = login?.mark ?? null;
          // The login the folder had when the tab opened is not news; a new or different one is.
          if (first === undefined) first = mark;
          else if (login && mark !== first) {
            setSignedIn(login);
            return;
          }
          timer = setTimeout(check, CHECK_MS);
        })
        .catch((error: unknown) => {
          console.error("sign-in not checked:", error);
          if (!stopped) timer = setTimeout(check, CHECK_MS);
        });
    };
    check();
    onCleanup(() => {
      stopped = true;
      clearTimeout(timer);
    });
  });
  return (
    <Show when={props.shown}>
      <NoteBar
        tone="wait"
        class="sign-in-bar"
        text="Sign in, then press Done. Claude Code's own welcome screens can be skipped."
      >
        <Button
          kind="primary"
          size="small"
          onClick={() => {
            props.onDone(signedIn());
          }}
        >
          Done
        </Button>
      </NoteBar>
      <Show when={popup()}>
        {(login) => (
          <SignedInPopup
            account={props.account.name}
            shown={login().shown}
            onDone={() => {
              props.onDone(signedIn());
            }}
            onKeep={() => {
              setKept(true);
            }}
          />
        )}
      </Show>
    </Show>
  );
}
