import { For, onCleanup, onMount, Show } from "solid-js";

import { backdropDismiss } from "./backdrop";
import { type Closing, workText } from "./closing";
import { keepInside } from "./ShortcutsSheet";
import type { TabId } from "./tree";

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
  let sheet: HTMLDivElement | undefined;
  const title = () => {
    const { what } = props.asked;
    if (what.kind === "window") return "Close Cerberus?";
    return what.kind === "tab"
      ? `Close ${props.place(what.id)}?`
      : `Remove ${props.project ?? "this project"} and close its tabs?`;
  };
  onMount(() => {
    const before = document.activeElement;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        // A dialog already open below this one keeps its place.
        event.stopImmediatePropagation();
        props.onKeep();
      } else if (event.key === "Tab" && sheet) {
        // That dialog keeps Tab inside itself, which would pull it out of here.
        event.stopImmediatePropagation();
        if (keepInside(sheet, event)) event.preventDefault();
      }
    };
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey, true);
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    });
    keep?.focus();
    props.onShown();
  });
  return (
    <div
      class="sheet-backdrop"
      {...backdropDismiss(() => {
        props.onKeep();
      })}
    >
      <div
        class="sheet notice-popup"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="close-title"
        aria-describedby="close-work"
        ref={(el) => {
          sheet = el;
        }}
      >
        <h2 id="close-title">{title()}</h2>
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
        <div class="env-actions">
          <button
            type="button"
            class="secondary"
            onClick={() => {
              props.onEnd();
            }}
          >
            End and close
          </button>
          <button
            type="button"
            ref={(el) => {
              keep = el;
            }}
            onClick={() => {
              props.onKeep();
            }}
          >
            Keep open
          </button>
        </div>
      </div>
    </div>
  );
}
