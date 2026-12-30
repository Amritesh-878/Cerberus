import { createSignal, onCleanup, onMount, Show, untrack } from "solid-js";

import { type TabName, TabLine } from "./Approvals";
import { createArmed } from "./arming";
import type { ServiceAsk, Verdict } from "./messaging";
import type { ProgramChoice } from "./pty";
import { ServiceFields } from "./ServiceFields";
import type { Draft } from "./services";
import { Actions } from "./ui/Ask";
import { Button } from "./ui/Button";
import { Note } from "./ui/Form";

/** A service a chat asks to add, to change, approve or reject. It takes no focus, and nothing runs before the click. */
export function ServiceApproval(props: {
  ask: ServiceAsk;
  /** The core is saving it. */
  saving: boolean;
  /** How many wait, this one among them. */
  waiting: number;
  name: TabName;
  shells: ProgramChoice[];
  usualShell: string | undefined;
  decide: (verdict: Verdict) => Promise<void>;
  /** Whether it is on screen, so nothing else takes its place while the user reads. */
  onShown: (shown: boolean) => void;
}) {
  const asked = untrack(() => props.ask.draft);
  const [draft, setDraft] = createSignal<Draft>(asked);
  const [deciding, setDeciding] = createSignal(false);
  const busy = () => deciding() || props.saving;
  const armed = createArmed(() => props.ask.id);
  const [error, setError] = createSignal<string>();
  onMount(() => {
    const { onShown } = props;
    onShown(true);
    onCleanup(() => {
      onShown(false);
    });
  });
  // One Google login per computer, so there is no account to name.
  const from = (): TabName =>
    props.ask.antigravity
      ? { ...props.name, accountId: undefined, account: "Antigravity" }
      : props.name;
  const edited = () => JSON.stringify(draft()) !== JSON.stringify(asked);
  const incomplete = () =>
    draft().name.trim() === "" || draft().command.trim() === "";
  const choose = (verdict: Verdict) => {
    setDeciding(true);
    setError(undefined);
    props
      .decide(verdict)
      .catch((failure: unknown) => setError(String(failure)))
      .finally(() => setDeciding(false));
  };

  return (
    <section
      class="approval service-approval"
      role="dialog"
      aria-labelledby="service-approval-title"
    >
      <header class="approval-head">
        <h2 id="service-approval-title">
          {props.ask.antigravity
            ? "New service from Gemini"
            : "New service from a chat"}
        </h2>
        <Show when={props.waiting > 1}>
          <span class="approval-count">1 of {props.waiting}</span>
        </Show>
      </header>
      <TabLine label="From" name={from()} />
      <div class="service-fields">
        <ServiceFields
          whole
          draft={draft()}
          onChange={(change) => setDraft((now) => ({ ...now, ...change }))}
          shells={props.shells}
          usualShell={props.usualShell}
          onError={setError}
        />
      </div>
      <Note>
        Approve only a command you know. It starts at once and runs hidden until
        you stop it or Cerberus closes.
      </Note>
      <Show when={error()}>
        {(message) => (
          <p class="error" role="alert">
            {message()}
          </p>
        )}
      </Show>
      <Actions end>
        <Button
          disabled={busy() || !armed()}
          onClick={() => {
            choose({ kind: "reject" });
          }}
        >
          Reject
        </Button>
        <Button
          kind="primary"
          disabled={busy() || !armed() || incomplete()}
          onKeyDown={(event) => {
            // Only a click or Space approves, so an Enter meant for a chat never runs a command.
            if (event.key === "Enter") event.preventDefault();
          }}
          onClick={() => {
            choose({ kind: "approve", draft: draft() });
          }}
        >
          {edited() ? "Approve edited" : "Approve"}
        </Button>
      </Actions>
    </section>
  );
}
