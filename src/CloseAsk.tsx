import { For, onMount, Show } from "solid-js";

import { type Closing, workText } from "./closing";
import type { TabId } from "./tree";
import { Button } from "./ui/Button";
import { Dialog, DialogActions } from "./ui/Dialog";

type Asked = NonNullable<ReturnType<Closing["question"]>>;

/** Asks once before a close ends work; Escape, a click outside and Enter all keep it. */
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
    return what.kind === "tab"
      ? `Close ${props.place(what.id)}?`
      : `Remove ${props.project ?? "this project"} and close its tabs?`;
  };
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
                    <Show when={props.asked.what.kind !== "tab"}>
                      <strong>{props.place(one.tab)}:</strong>{" "}
                    </Show>
                    {workText(one)}
                  </p>
                )}
              </For>
              <p>Closing ends what is running.</p>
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
          End and close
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
          Keep open
        </Button>
      </DialogActions>
    </Dialog>
  );
}
