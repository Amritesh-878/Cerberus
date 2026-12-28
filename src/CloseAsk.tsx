import { For, onMount, Show } from "solid-js";

import { type Closing, servicesText, workText } from "./closing";
import type { TabId } from "./tree";
import { Button } from "./ui/Button";
import { Dialog, DialogActions } from "./ui/Dialog";

type Asked = NonNullable<ReturnType<Closing["question"]>>;

/** Asks once before a close or Resume chat ends work; Escape, a click outside and Enter all keep it. */
export function CloseAsk(props: {
  asked: Asked;
  /** The project's name, for a question about one. */
  project: string | undefined;
  /** Where a tab is, as "alpha / planner". */
  place: (id: TabId) => string;
  onShown: () => void;
  onEnd: () => void;
  onKeep: () => void;
}) {
  let keep: HTMLButtonElement | undefined;
  const title = () => {
    const { what } = props.asked;
    if (what.kind === "window") return "Close Cerberus?";
    if (what.kind === "resume") return "End the shell and resume the chat?";
    return what.kind === "tab"
      ? `Close ${props.place(what.id)}?`
      : `Remove ${props.project ?? "this project"} and close its tabs?`;
  };
  const resumes = () => props.asked.what.kind === "resume";
  onMount(() => {
    props.onShown();
  });
  return (
    <Dialog
      alert
      over
      titleId="close-title"
      title={title()}
      describedBy="close-work"
      class="notice-popup"
      onDismiss={() => {
        props.onKeep();
      }}
      focus={() => keep}
    >
      <div id="close-work">
        <Show
          when={props.asked.work}
          fallback={
            <p>Cerberus couldn't check what is running. It would end.</p>
          }
        >
          {(work) => (
            <>
              <For each={work()}>
                {(one) => (
                  <p>
                    <Show when={!resumes() && props.asked.what.kind !== "tab"}>
                      <strong>{props.place(one.tab)}:</strong>{" "}
                    </Show>
                    {workText(one)}
                  </p>
                )}
              </For>
              <Show when={props.asked.services.length > 0}>
                <p>
                  <strong>Services:</strong>{" "}
                  {servicesText(props.asked.services)}
                </p>
              </Show>
              <p>{resumes() ? "Resuming" : "Closing"} ends what is running.</p>
            </>
          )}
        </Show>
        <Show when={props.asked.what.kind === "project"}>
          <p>The folder stays.</p>
        </Show>
      </div>
      <DialogActions>
        <Button
          onClick={() => {
            props.onEnd();
          }}
        >
          {resumes() ? "End and resume" : "End and close"}
        </Button>
        <Button
          kind="primary"
          ref={(el) => {
            keep = el;
          }}
          onClick={() => {
            props.onKeep();
          }}
        >
          {resumes() ? "Keep the shell" : "Keep open"}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
